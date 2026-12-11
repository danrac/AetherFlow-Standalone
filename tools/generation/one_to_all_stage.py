"""Bounded native-Metal stages for the explicit One-to-All body-motion workflow.

CPU: codec/file I/O, scalar control and pose-vector geometry only. Neural layers,
image normalization, pose raster, all pixel resizing and packing remain on GPU.
"""
import gc,hashlib,json,os,sys,time,contextlib
from pathlib import Path
os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',PYTORCH_MPS_HIGH_WATERMARK_RATIO='0.75',PYTORCH_MPS_LOW_WATERMARK_RATIO='0.5',HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1',PYTHONDONTWRITEBYTECODE='1')
HELPERS=Path(__file__).resolve().parent
sys.path.insert(0,str(HELPERS))

EVENT_STDOUT=sys.stdout
def emit(message):
    print(json.dumps({'progress':message}),file=EVENT_STDOUT,flush=True)

def digest(path):
    h=hashlib.sha256()
    with Path(path).open('rb') as f:
        for b in iter(lambda:f.read(8*1024**2),b''):h.update(b)
    return h.hexdigest()

def main():
    if len(sys.argv)!=4:raise ValueError('Expected stage, canonical library and owned job')
    stage,library,job=sys.argv[1],Path(sys.argv[2]),Path(sys.argv[3])
    if stage not in ('pose','encode','sample-probe','sample','decode'):raise ValueError('Unsupported One-to-All stage')
    if not library.is_absolute() or library.resolve(strict=True)!=library or not job.is_absolute() or job.resolve(strict=True)!=job:raise ValueError('Canonical library/job required')
    cfg=json.loads((job/'request.json').read_text());W,H=cfg['width'],cfg['height'];T,FPS=cfg['video']['frames'],cfg['video']['fps']
    if (W,H,T,FPS)!=(384,512,25,24):raise ValueError('Unqualified One-to-All output recipe')
    core=job/'core';sys.path.insert(0,str(core))
    import importlib.metadata
    versions={'torch':'2.15.0' if stage in ('pose','sample','sample-probe') else '2.5.1','diffusers':'0.38.0','transformers':'4.57.6','safetensors':'0.8.0','numpy':'1.26.4','Pillow':'11.3.0','accelerate':'1.14.0'}
    if stage=='pose':versions.update({'timm':'1.0.28','einops':'0.8.2','opencv-python':'4.11.0.86'})
    for name,expected in versions.items():
        if importlib.metadata.version(name).split('+')[0]!=expected:raise RuntimeError('One-to-All runtime changed: '+name)
    import torch,numpy as np
    from safetensors.torch import load_file,save_file
    if not torch.backends.mps.is_available():raise RuntimeError('Native Metal required; CPU inference is unavailable')
    torch.set_num_threads(4);torch.mps.set_per_process_memory_fraction(.75)
    start=time.monotonic();shape=(1,16,(T-1)//4+1,H//8,W//8)
    def memory():return {'current':torch.mps.current_allocated_memory(),'driver':torch.mps.driver_allocated_memory(),'recommended':torch.mps.recommended_max_memory()}
    report={'stage':stage,'torch':torch.__version__,'cpu_fallback':False,'recipe':'body-motion / no facial anatomy fabrication','width':W,'height':H,'frames':T,'fps':FPS}
    def check(x,expected=None):
        if x.device.type!='mps' or not bool(torch.isfinite(x).all().item()) or expected is not None and tuple(x.shape)!=tuple(expected):raise ValueError('Invalid native tensor/shape/values')
        return x
    def save(name,tensors):
        path=job/name
        if path.exists():raise ValueError('Refusing to overwrite stage tensor '+name)
        save_file({k:v.detach().to('cpu').contiguous() for k,v in tensors.items()},str(path))
    def load(name):return load_file(str(job/name),device='cpu')
    def finish():
        torch.mps.synchronize();report.update(seconds=time.monotonic()-start,memory=memory());(job/(stage+'-report.json')).write_text(json.dumps(report,indent=2));emit('One-to-All · '+stage+' complete')
    if stage=='pose':
        from PIL import Image
        from wholebody_mps import load_model,crop_normalize,decode_dark
        from dwpose_adapter import wholebody133_to_dwpose,flat_arrays
        from motion_alignment import reference_aspect_geometry,subject_bbox_after_aspect_crop,align_manual_body18,align_automatic_body13
        from pose_raster_mps import MPSRenderer
        media=json.loads((job/'media.json').read_text())
        def codec_image(relative):
            path=job/relative
            if path.resolve(strict=True).parent!=path.parent.resolve() or path.is_symlink():raise ValueError('Redirected image snapshot')
            with Image.open(path) as im:
                if getattr(im,'n_frames',1)!=1 or im.getexif().get(274,1)!=1 or im.mode not in ('RGB','RGBA','L'):raise ValueError('Use an upright RGB/RGBA/grayscale PNG/JPEG reference')
                if im.width>4096 or im.height>4096 or im.width*im.height>8*1024**2:raise ValueError('Reference exceeds native pixel budget')
                a=np.array(im,copy=True)
            x=torch.from_numpy(a).to('mps',dtype=torch.float32)
            if x.ndim==2:x=x[...,None].expand(-1,-1,3)
            if x.shape[2]==4:x=x[:,:,:3]*(x[:,:,3:4]/255)+255*(1-x[:,:,3:4]/255)
            return check(x)
        rgb=codec_image(media['reference']['file']);rh,rw,_=rgb.shape
        if (rw,rh)!=(cfg['reference']['width'],cfg['reference']['height']):raise ValueError('Reference dimensions changed')
        ref_sha=digest(job/media['reference']['file'])
        model=load_model(library/'models/one-to-all-motion-pilot/vitpose-h-wholebody.pth')
        renderer=MPSRenderer();reference_pose=None
        def predict(pixels,bbox,inverse=None):
            with torch.inference_mode():
                prepared,g=crop_normalize(pixels.permute(2,0,1).unsqueeze(0),bbox)
                result=decode_dark(model(prepared),g)[0]
                result[:,:2]/=result.new_tensor([pixels.shape[1],pixels.shape[0]])
                if inverse is not None:
                    scale,offset=inverse;result[:,:2]=result[:,:2]*result.new_tensor(scale)+result.new_tensor(offset)
                # Final small coordinate output only. No heatmap/activation CPU processing.
                return wholebody133_to_dwpose(result.float().cpu().numpy())
        if cfg['reference_pose_mode']=='automatic':
            emit('One-to-All · estimating reference body pose')
            reference_pose=predict(rgb,cfg['reference_subject_bbox'])
        sw,sh=media['motion']['width'],media['motion']['height']
        geom=reference_aspect_geometry((sw,sh),(rw,rh));left,top,right,bottom=geom['crop_pixels_xyxy']
        roi=subject_bbox_after_aspect_crop(cfg['motion']['subject_bbox'],geom)
        box=roi['nn_roi_intersection']
        report['subject_roi']=roi
        inverse=([(right-left)/sw,(bottom-top)/sh],[left/sw,top/sh]);poses=[]
        frames=media['frames']
        if len(frames)!=T:raise ValueError('Timestamp selection returned wrong frame count')
        with torch.inference_mode():
            for i,row in enumerate(frames):
                path=job/row['raw_file']
                if path.is_symlink() or path.stat().st_size!=sw*sh*3:raise ValueError('Invalid selected RGB codec frame')
                arr=np.fromfile(path,dtype=np.uint8).reshape(sh,sw,3)
                frame=torch.from_numpy(arr).to('mps',dtype=torch.float32)
                # Same center aspect crop/resize precedes NN as native author preprocessing.
                frame=renderer.resize_rgb(frame,target=(rw,rh)).float()
                poses.append(predict(frame,box,inverse));emit(f'One-to-All · motion poses {i+1}/{T}')
                del frame,arr
        del model;gc.collect();torch.mps.empty_cache()
        np.savez(job/'observed-pose-vectors.npz',**{k:np.stack([flat_arrays(p)[k] for p in poses]) for k in flat_arrays(poses[0])})
        args=dict(source_size=(sw,sh),reference_size=(rw,rh),subject_bbox=cfg['motion']['subject_bbox'],actual_reference_sha256=ref_sha,confidence_threshold=.3,anchor_index=None,preserve_reference_lengths=True)
        if cfg['reference_pose_mode']=='manual_imported':
            aligned,ref,alignment=align_manual_body18(poses,cfg['reference_pose'],**args)
        else:aligned,ref,alignment=align_automatic_body13(poses,reference_pose,**args)
        preview=job/'pose-preview';preview.mkdir(exist_ok=False)
        def png(name,tensor):Image.fromarray(tensor.to('cpu').numpy()).save(preview/name)
        image=renderer.resize_rgb(rgb,target=(W,H));ref_map=renderer.render(ref,height=rh,width=rw,target=(W,H),reference=True)
        png('reference.png',image);png('reference-pose.png',ref_map);maps=[]
        for i,p in enumerate(aligned):
            value=renderer.render(p,height=rh,width=rw,target=(W,H),reference=True)
            png(f'motion-{i:05d}.png',value);maps.append(value)
        def normalized(x):return x.permute(2,0,1).unsqueeze(0).unsqueeze(2).float()/255*2-1
        pose=torch.stack(maps).permute(3,0,1,2).unsqueeze(0).float()/255*2-1
        image_t=normalized(image);image_pose=normalized(ref_map);mask=torch.zeros((1,1,1,H,W),device='mps')
        save('conditioning.safetensors',{'image':image_t,'image_pose':image_pose,'pose':pose,'mask':mask})
        np.savez(job/'aligned-pose-vectors.npz',**{k:np.stack([flat_arrays(p)[k] for p in aligned]) for k in flat_arrays(aligned[0])})
        report.update(alignment=alignment,pose_shape=list(pose.shape),reference_image_sha256=ref_sha,pose_backend='ViTPose-H wholebody Torch checkpoint / nativeMPS / explicit subject crop',pixel_path='Measured Metal raster approximation with author geometry/color recipe; facial/head motion deliberately omitted in body-only alignment')
        (job/'pose-receipt.json').write_text(json.dumps(report,indent=2));finish();return
    if stage=='encode':
        from wan_quality_worker import load_vae
        cond={k:v.to('mps',dtype=torch.float32) for k,v in load('conditioning.safetensors').items()}
        check(cond['image'],(1,3,1,H,W));check(cond['image_pose'],(1,3,1,H,W));check(cond['pose'],(1,3,T,H,W));check(cond['mask'],(1,1,1,H,W))
        vae=load_vae(library,torch.float32)
        with torch.inference_mode():
            def encode(x):
                z=vae.encode(x).latent_dist.mode();mean=z.new_tensor(vae.config.latents_mean).view(1,16,1,1,1);std=z.new_tensor(vae.config.latents_std).view(1,16,1,1,1)
                return check((z-mean)/std,(1,16,1,H//8,W//8))
            ref=torch.cat([encode(cond['image']),encode((cond['mask']*2-1).repeat(1,3,1,1,1))],dim=1)
            black=encode(torch.full_like(cond['image'],-1));null=torch.cat([black,black],dim=1)
        save('encoded-conditioning.safetensors',{'reference':ref,'null_reference':null,'image_pose':cond['image_pose'],'pose':cond['pose']});finish();return
    if stage in ('sample','sample-probe'):
        from safetensors import safe_open
        from diffusers import FlowMatchEulerDiscreteScheduler
        from opensora.model_variants.wanx_diffusers_src import WanTransformer3DModel_Refextractor_2D_Controlnet_prefix as Model
        if torch.mps.driver_allocated_memory()+4_500_000_000+6*1024**3>.75*torch.mps.recommended_max_memory():raise RuntimeError('Insufficient bounded Metal model/working memory')
        configs=core/'configs';weights=library/'models/one-to-all-1.3b-v1-pilot'
        with torch.device('meta'):
            model=Model.from_config(str(configs/'wan2.1_t2v_1.3b.json'))
            model.set_up_controlnet(str(configs/'wan2.1_t2v_1.3b_controlnet_2.json'),torch.bfloat16)
            model.set_up_refextractor(str(configs/'wan2.1_t2v_1.3b_refextractor_2d_withmask2.json'),torch.bfloat16)
        for owner in (model,model.refextractor):
            old=owner.rope;owner.rope=type(old)(old.attention_head_dim,old.patch_size,old.max_seq_len)
        index=json.loads((weights/'model.safetensors.index.json').read_text());state={}
        for shard in sorted(set(index['weight_map'].values())):
            if Path(shard).name!=shard:raise ValueError('Invalid model shard path')
            with safe_open(weights/shard,framework='pt',device='cpu') as f:
                for key in f.keys():state[key]=f.get_tensor(key).to('mps',dtype=torch.bfloat16)
        model.load_state_dict(state,strict=True,assign=True);del state;gc.collect();model.requires_grad_(False).eval()
        if any(p.is_meta or p.device.type!='mps' for p in model.parameters()):raise ValueError('Incomplete native model placement')
        cond={k:v.to('mps',dtype=torch.bfloat16) for k,v in load('encoded-conditioning.safetensors').items()}
        for key,expected in [('reference',(1,32,1,H//8,W//8)),('null_reference',(1,32,1,H//8,W//8)),('pose',(1,3,T,H,W)),('image_pose',(1,3,1,H,W))]:check(cond[key],expected)
        def text(name):
            a=np.load(job/(name+'.npy'),allow_pickle=False)
            if a.shape!=(1,512,4096) or a.dtype!=np.float32:raise ValueError('Invalid UMT5 output')
            return check(torch.from_numpy(a).to('mps',dtype=torch.bfloat16))
        positive,negative=text('positive'),text('negative');torch.manual_seed(cfg['seed']);latents=torch.randn(shape,device='mps',dtype=torch.bfloat16)
        scheduler=FlowMatchEulerDiscreteScheduler(shift=7.,num_train_timesteps=1000,use_dynamic_shifting=False);scheduler.set_timesteps(30,device='mps');null_pose=torch.full_like(cond['pose'],-1)
        def forward(t,ref,pose,prompt,image_pose,scale):
            return check(model(hidden_states=latents,timestep=t.expand(1),encoder_hidden_states=prompt,controlnet_cond=pose,image_latents=ref,image_pose=image_pose,conditioning_scale=scale,token_replace=False,return_dict=False)[0],shape)
        with torch.inference_mode():
            for i,t in enumerate(scheduler.timesteps):
                tick=time.monotonic();full=forward(t,cond['reference'],cond['pose'],positive,cond['image_pose'],1.)
                if stage=='sample-probe':
                    torch.mps.synchronize();report.update(finite=True,forward_seconds=time.monotonic()-tick,estimated_sampling_seconds=(time.monotonic()-tick)*90);finish();return
                unconditional=forward(t,cond['null_reference'],null_pose,negative,null_pose[:,:,:1],0.)
                ref_unconditional=forward(t,cond['null_reference'],cond['pose'],positive,cond['image_pose'],1.)
                predicted=unconditional+1.5*(ref_unconditional-unconditional)+2.5*(full-ref_unconditional)
                latents=check(scheduler.step(predicted,t,latents,return_dict=False)[0],shape)
                del full,unconditional,ref_unconditional,predicted;torch.mps.synchronize()
                with (job/'sampling-progress.jsonl').open('a') as f:f.write(json.dumps({'step':i+1,'steps':30,'seconds':time.monotonic()-tick,'memory':memory()})+'\n')
                emit(f'One-to-All · sampling {i+1}/30')
        save('latents.safetensors',{'latents':latents});report.update(finite=True,steps_completed=30);finish();return
    if stage=='decode':
        import subprocess
        from wan_quality_worker import load_vae
        from exact_mps_upsample import install_on_vae
        vae=load_vae(library,torch.bfloat16);report['exact_value_copy_modules']=install_on_vae(vae);chunks=[]
        def after_chunk(module,args,output):
            torch.mps.synchronize();torch.mps.empty_cache();chunks.append(memory());emit(f'One-to-All · decoding chunk {len(chunks)}/7')
        handle=vae.decoder.register_forward_hook(after_chunk);z=check(load('latents.safetensors')['latents'].to('mps',dtype=torch.bfloat16),shape)
        with torch.inference_mode():
            mean=z.new_tensor(vae.config.latents_mean).view(1,16,1,1,1);std=z.new_tensor(vae.config.latents_std).view(1,16,1,1,1)
            video=check(vae.decode(z*std+mean,return_dict=False)[0],(1,3,T,H,W));handle.remove()
            rgb=((video[0].permute(1,2,3,0).float()/2+.5).clamp(0,1)*255).round().to(torch.uint8)
            raw=rgb.to('cpu').numpy().tobytes()
        ffmpeg=json.loads((job/'media.json').read_text())['ffmpeg'];result=job/'result.mp4'
        if result.exists():raise ValueError('Refusing overwrite of generated movie')
        subprocess.run([ffmpeg,'-n','-v','error','-f','rawvideo','-pix_fmt','rgb24','-s',f'{W}x{H}','-r',str(FPS),'-i','-','-c:v','libx264','-crf','17','-pix_fmt','yuv420p',str(result)],input=raw,check=True,timeout=120)
        report.update(finite=True,decoder_chunks=chunks,output_sha256=digest(result));finish()

if __name__=='__main__':
    try:
        with contextlib.redirect_stdout(sys.stderr):main()
    except Exception as e:
        print(json.dumps({'error':str(e)[:1800]}),flush=True);raise
