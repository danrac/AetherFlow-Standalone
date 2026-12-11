"""Bounded offline One-to-All leaf coordinator; standard library only.

Original source media is witnessed and snapshotted before codec use. Pixel work
outside codecs belongs to authenticated native-MPS stages. All children inherit
the app's cancellable, network-denied process group; no detached subprocesses.
"""
import hashlib
import importlib.util
import json
import math
import os
from pathlib import Path
import queue
import re
import stat
import subprocess
import sys
import threading
import time
import zipfile

# Filled by the source owner only after stage/core and media freeze. Empty pins
# are a deliberate fail-closed refusal, never an unverified development bypass.
CORE_SHA='c80761d7a1d1af610465703bbbec51c9ed1aaaac36accfd0fb2998a1c1a521bc'
CORE_FILES={'LICENSE': 'c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4', 'THIRD_PARTY_NOTICES.txt': '9da550bfad0082b29d8bc09fb4484bb2dbbc5e45b6781aa0ad376c8eaa55c28a', 'configs/wan2.1_t2v_1.3b.json': '5351f8efdbdd3561b2a0036b64de43469fc788d64feabe45a0622ec05b553a26', 'configs/wan2.1_t2v_1.3b_controlnet_2.json': 'fa530691fd640c634aa99ab30e440b3113fb3dbf7de78812928e190196566621', 'configs/wan2.1_t2v_1.3b_refextractor_2d_withmask2.json': '18a3fd70ca4e228de3a33987f7a6481f30e4b30e8ced4f2ad59a63926822ba59', 'dwpose_adapter.py': '05aa8341a5393cb06d37d01288cd04691db96495ca86cf875dead635f745feb9', 'exact_mps_upsample.py': '897979073a7d714f84ecc5c1ff3485e0bfa22a8a6e881fce47657d316f6d0158', 'motion_alignment.py': '42769e3831048031d781ad60909bc6584d7548db8b4a6167cda220b67cef0e07', 'opensora/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/controlnet_modules/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/controlnet_modules/controlnet.py': '59f09dbe7e33f58b53979de3d1b31a0cece5a1253433f38966d7640c950fa56a', 'opensora/model_variants/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/model_variants/wanx_diffusers_src/__init__.py': '14fb8b1fc77cb351088696faf9656f2fc0bd363dcd199b6f2a91986fda3eab42', 'opensora/model_variants/wanx_diffusers_src/activations.py': '8c6f0daa898a28ff0c1c16bfdd72b0181818b11da7feceede05b75f549578a06', 'opensora/model_variants/wanx_diffusers_src/attention.py': 'b66c29470830715297cf84cdbc16b69186cc0a18230638f79e4a00a762bec66d', 'opensora/model_variants/wanx_diffusers_src/attention_processor.py': '894c492db0d0830a02a958942a68a8e75e9f84ac8481897925adeff12c106991', 'opensora/model_variants/wanx_diffusers_src/controlnet.py': '67084d9711b9090db67e3a886feaa47a9a8956969c307c1609c7e657cf669b0d', 'opensora/model_variants/wanx_diffusers_src/controlnet_free.py': '153c6f21cb3b4932777d3fd94d2f49fd5269f4e3d7ea78ef387aff05577078e8', 'opensora/model_variants/wanx_diffusers_src/controlnet_ref.py': 'bfac6c138d0cf053f18379b8ce6e86687f01c3a3766ccbff900f948e628f7da1', 'opensora/model_variants/wanx_diffusers_src/controlnet_ref2.py': 'e240f516ff93f4e797209a606ddbf8bdf05bbda7a3def021353156690468a05c', 'opensora/model_variants/wanx_diffusers_src/embeddings.py': '30e40754161572b8b32048daab2616d2ebc6761bf63f33037011bbbb9b723d49', 'opensora/model_variants/wanx_diffusers_src/mps_rotary.py': '2f517f5307ba7b4260ad3eed91dbbe042bfe7c9ebacb54996b57b9248bd530e2', 'opensora/model_variants/wanx_diffusers_src/normalization.py': '353fc52cbcc300b038c35b3349db16a80aeabd84dc642eac00fa86596b02361f', 'opensora/model_variants/wanx_diffusers_src/refextractor.py': '1b50203ffbd325ef1b6ffc3e140b99c8efa0b805f14422904ad9dab372ac7579', 'opensora/model_variants/wanx_diffusers_src/refextractor_2d.py': '64c8d20ae9d7b2b482d9b2dabe30af387f84e9878819d960ec45f1a4456595f6', 'opensora/model_variants/wanx_diffusers_src/transformer_wan.py': 'cb01d5f689c27d318e0c35921f3e26ce349c8c3811ca0347d17871857ad65164', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_controlnet.py': '31c15452384fb07081c9a505e35dd5e512c4c311ea7104564d73a30b28335f91', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_pose.py': '6adddd64aa2895131a2e1f4ca686c6d05b48a484e4ce62323f55fb71d0012d21', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor.py': 'd09a4fa5d2307362ad1fb0f83bfaa470b5fb9d085eda9242f5b081d4352f0b74', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d.py': 'b92792bc4fa6a911c9a614e56a2138494887e66d06854450100708bb5679b32d', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d_controlnet_last_prefix.py': '70ce073c5cabc22ae8ad4041f340ccf57b217d3df031d19358c470b253e756a0', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d_pose.py': 'ed5f22464a22cc979fddc361d252cfdbde017cd1f576e0c8d6017bfdd7f514dc', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d_pose_last.py': 'dfb97d52b9feb5b7d2c9f0bb3b814a6ccb3acd58916c761c81a4966850cfd0d4', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d_split_q.py': 'f35227ed9c357bf25afc77e79085e44e94fabb50e63246e74d50f671fba558e8', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_2d_split_q_pose.py': '0d4bcc9f4ff27c6b2b80645a20226ad60bbad0e50861f5cd2791ac6ae8b24727', 'opensora/model_variants/wanx_diffusers_src/transformer_wan_refextractor_controlnet.py': '31c15452384fb07081c9a505e35dd5e512c4c311ea7104564d73a30b28335f91', 'opensora/model_variants/wanx_diffusers_src/utils.py': '200599e8e43563ace908cb22a732297414cfb779a8444294f00d43f26fb28243', 'opensora/sample/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/sample/pipeline_wanx_vhuman_tokenreplace.py': 'b231c67a3b36c17a719d2be1afcfba499308fbd900947f327383f9485f81e5f4', 'opensora/vae_variants/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/vae_variants/hunyuan_vae_src/__init__.py': 'e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855', 'opensora/vae_variants/hunyuan_vae_src/autoencoder_kl_causal_3d.py': '4c62af54cbdd1fa5b9a8721100b9e8ee16f6466e901a338d44ba93fd85bd0cfd', 'opensora/vae_variants/hunyuan_vae_src/unet_causal_3d_blocks.py': '7b11ba0eca7f78e87e93775f020060df05bceea4612dc27c95e5a9d892416656', 'opensora/vae_variants/hunyuan_vae_src/vae.py': 'ec0fcf49ff50e2ed8a369f6822d5759a0fc06e6bc77e4f72d82724bf31db1604', 'pose_raster_mps.py': 'e404fc6c63a57648592639d321a68b030cdb4f8803db13e621cdb6649be703a1', 'reference-packet/pinned-retarget_pose.py': '573c9643fa5a009a2809d1c8475c9cbac2b946aa128b7b3484b4f545a14f2fa5', 'upstream/JunkyByte__easy_ViTPose__vit_models__backbone__vit.py': '86643ef5977ec6e2445e2d5fb1014d37736d32c4e409f7ea3a21d867f07e92a9', 'upstream/One-to-All-LICENSE.txt': 'c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4', 'upstream/ViTPose-model-LICENSE.txt': 'aa2c6f3408169b96e5547c875deb481c91502514c1885fa0acb4b596c8909cb9', 'upstream/easy-ViTPose-LICENSE.txt': 'c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4', 'wholebody_mps.py': '44508a46eb568b3e04097b7711bb8b1c4cb17cc3bc3a98b4c58e470d39aa3766'}
MEDIA_SHA='c45fec6f4571be42d491c08f7d84ad67bff88807ab69ae58d0b003ead34c20c2'

PINS={
 'runtime/stable-diffusion.cpp-f036d77/bin/sd-cli':'a577595f0a29b0512e840ebb9e45a94b77e0674c1d34197dcf3398c7c6dbf21b',
 'models/wan2.1-vace-1.3b-pilot/umt5/umt5-xxl-encoder-Q4_K_M.gguf':'17cf97a5bbbc60a646d6105b832b6f657ce904a8a1ad970e4b59df0c67584a40',
 'models/wan2.1-vace-1.3b-pilot/vae/split_files/vae/wan_2.1_vae.safetensors':'2fc39d31359a4b0a64f55876d8ff7fa8d780956ae2cb13463b0223e15148976b',
 'models/one-to-all-1.3b-v1-pilot/model.safetensors.index.json':'53dac13fd97a73a0438baf0cda3c1bfe507fc66d4eda80ad9378229bf3db7bf0',
 'models/one-to-all-1.3b-v1-pilot/model-00001-of-00002.safetensors':'a617f47fe884293b967b17b4024f5ae458c2c4b5a6c0d418578e60b99ad46e83',
 'models/one-to-all-1.3b-v1-pilot/model-00002-of-00002.safetensors':'892927784872a0f8610609cf9da7d087b92073890f8272471d85126579b727d3',
 'models/one-to-all-motion-pilot/vitpose-h-wholebody.pth':'dbed01fd5bb221610bf26434ec63426025f76eaca46f6177db71c9771a43316c',
}
VERSIONS={'diffusers':'0.38.0','transformers':'4.57.6','safetensors':'0.8.0','accelerate':'1.14.0','numpy':'1.26.4','Pillow':'11.3.0'}
POSE_VERSIONS={'timm':'1.0.28','einops':'0.8.2','opencv-python':'4.11.0.86'}
NEGATIVE='black background, Aerial view, aerial view, overexposed, low quality, deformation, a poor composition, bad hands, bad teeth, bad eyes, bad limbs, distortion'
PROVIDER='One-to-All 1.3B / FlowMatchEuler30 shift7 / imageCFG2.5 poseCFG1.5 / explicit motion PTS / native MPS pilot'
TIMEOUT_SECONDS=89*60


def emit(**event):print(json.dumps(event),flush=True)


def digest(path):
    value=hashlib.sha256()
    with Path(path).open('rb') as stream:
        for chunk in iter(lambda:stream.read(8*1024**2),b''):value.update(chunk)
    return value.hexdigest()


def fields(value,expected,label):
    if not isinstance(value,dict) or set(value)!=set(expected):raise ValueError('Invalid '+label+' fields')


def integer(value,low,high):return type(value)==int and low<=value<=high


def number(value):return type(value) in (int,float) and math.isfinite(value)


def bbox(value):
    return isinstance(value,list) and len(value)==4 and all(number(x) and 0<=x<=1 for x in value) and value[0]<value[2] and value[1]<value[3]


def validate_reference_pose(value):
    fields(value,('reference_image_sha256','body'),'BODY18 reference pose')
    if not isinstance(value['reference_image_sha256'],str) or re.fullmatch('[0-9a-f]{64}',value['reference_image_sha256']) is None:
        raise ValueError('BODY18 reference requires a lower-case SHA256')
    body=value['body']
    if not isinstance(body,list) or len(body)!=18:raise ValueError('Exactly18 explicit BODY18 joints required')
    for joint in body:
        fields(joint,('position','visible','confidence'),'reference joint')
        pos,visible,confidence=joint['position'],joint['visible'],joint['confidence']
        if (not isinstance(pos,list) or len(pos)!=2 or not all(number(x) and 0<=x<=1 for x in pos)
                or type(visible)!=bool or not number(confidence)
                or (visible and not 0<confidence<=1) or (not visible and (confidence!=0 or pos!=[0,0]))):
            raise ValueError('Invalid explicit BODY18 visibility/coordinates/confidence')
    if not any(j['visible'] for j in body):raise ValueError('Reference BODY18 has no visible joints')


def validate_source(value,kind):
    fields(value,('asset_id','path','width','height','kind','identity'),'original source')
    if (not isinstance(value['asset_id'],str) or not 1<=len(value['asset_id'])<=128 or value['kind']!=kind
            or not integer(value['width'],1,4096) or not integer(value['height'],1,4096)
            or value['width']*value['height']>8*1024**2 or not isinstance(value['path'],str)
            or not 1<=len(value['path'])<=8192 or '\0' in value['path']):
        raise ValueError('Original media exceeds the pilot metadata envelope')
    path=Path(value['path'])
    if not path.is_absolute() or path.resolve(strict=True)!=path or not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError('Original input must be a canonical regular file')
    extensions=('.png','.jpg','.jpeg') if kind=='image' else ('.mp4','.mov','.mkv','.webm')
    if path.suffix.lower() not in extensions:raise ValueError('Unsupported original pilot media format')
    witness=value['identity'];fields(witness,('bytes','modified_ns','device','inode'),'source identity')
    maximum=64*1024**2 if kind=='image' else 2*1024**3
    if (not integer(witness['bytes'],1,maximum) or not integer(witness['modified_ns'],0,2**128-1)
            or not integer(witness['device'],0,2**64-1) or not integer(witness['inode'],0,2**64-1)):
        raise ValueError('Original source identity is missing or exceeds pilot byte limits')
    current=path.lstat()
    actual=dict(bytes=current.st_size,modified_ns=current.st_mtime_ns,device=current.st_dev,inode=current.st_ino)
    if actual!=witness:raise ValueError('Original media changed since graph admission')


def validate_request(request):
    fields(request,('protocol','operation','prompt','seed','width','height','video','motion','reference_subject_bbox','reference_pose_mode','reference_pose','reference','motion_source'),'One-to-All request')
    if (type(request['protocol'])!=int or request['protocol']!=1 or request['operation']!='one_to_all_generate'
            or not isinstance(request['prompt'],str) or len(request['prompt'].encode())>4096
            or not integer(request['seed'],0,2**32-1) or type(request['width'])!=int or type(request['height'])!=int
            or (request['width'],request['height'])!=(384,512)):
        raise ValueError('One-to-All supports only its qualified384x512 output recipe')
    fields(request['video'],('frames','fps'),'video recipe')
    if type(request['video']['frames'])!=int or type(request['video']['fps'])!=int or request['video']!={'frames':25,'fps':24}:
        raise ValueError('One-to-All pilot requires25frames at24fps')
    motion=request['motion'];fields(motion,('start_frame','end_frame','subject_bbox'),'motion settings')
    if (not integer(motion['start_frame'],0,216000) or not integer(motion['end_frame'],0,216000)
            or not motion['start_frame']<motion['end_frame'] or motion['end_frame']-motion['start_frame']>=4096
            or not bbox(motion['subject_bbox']) or not bbox(request['reference_subject_bbox'])):
        raise ValueError('Choose a bounded original source-frame window and explicit normalized subject boxes')
    mode=request['reference_pose_mode']
    if mode not in ('automatic','manual_imported'):raise ValueError('Unsupported reference pose mode')
    if request['reference_pose'] is not None:validate_reference_pose(request['reference_pose'])
    if mode=='manual_imported' and request['reference_pose'] is None:raise ValueError('Import explicit image-bound BODY18 reference joints')
    validate_source(request['reference'],'image');validate_source(request['motion_source'],'video')
    return request


def load_media_helper():
    path=Path(__file__).resolve().with_name('one_to_all_media.py')
    if not re.fullmatch('[0-9a-f]{64}',MEDIA_SHA) or digest(path)!=MEDIA_SHA:
        raise ValueError('One-to-All media helper is not frozen/authenticated')
    spec=importlib.util.spec_from_file_location('authenticated_one_to_all_media',path)
    module=importlib.util.module_from_spec(spec);spec.loader.exec_module(module)
    return module


def verify_dependencies(library):
    if not library.is_absolute() or library.resolve(strict=True)!=library or not library.is_dir():raise ValueError('Choose a canonical installed model library')
    for name,expected in PINS.items():
        path=library/name
        if path.resolve(strict=True)!=path or not path.is_file() or digest(path)!=expected:raise ValueError('One-to-All dependency changed: '+name)
        emit(progress='Verified One-to-All dependency: '+path.name)


def runtime_python(library,fast):
    runtime=library/('runtime/wan-quality-fast-mps/venv' if fast else 'runtime/wan-lora-mps-pilot/venv')
    if runtime.resolve(strict=True)!=runtime or not (runtime/'pyvenv.cfg').is_file() or not (runtime/'bin/python').is_file():raise ValueError('Qualified native MPS runtime is missing or redirected')
    return runtime/'bin/python'


def check_runtime(python,fast,media):
    versions=dict(VERSIONS,torch='2.15.0' if fast else '2.5.1')
    if fast:versions.update(POSE_VERSIONS)
    code='import sys,json,importlib.metadata as m; print(json.dumps({"python":list(sys.version_info[:2]),"packages":{k:m.version(k).split("+")[0] for k in '+repr(list(versions))+'}}))'
    actual=json.loads(media.capture([str(python),'-I','-B','-c',code],timeout=30,max_bytes=8192))
    if actual!={'python':[3,12],'packages':versions}:raise ValueError('One-to-All runtime versions changed; restore qualified local runtimes')
    return actual


def verify_core(path):
    if not re.fullmatch('[0-9a-f]{64}',CORE_SHA) or not CORE_FILES or digest(path)!=CORE_SHA:raise ValueError('One-to-All core is not frozen/authenticated')
    with zipfile.ZipFile(path) as archive:
        files=[x for x in archive.infolist() if not x.is_dir()]
        if len(files)>256 or len({x.filename for x in files})!=len(files) or {x.filename for x in files}!=set(CORE_FILES):raise ValueError('Core ZIP inventory mismatch')
        if sum(x.file_size for x in files)>16*1024**2:raise ValueError('Core ZIP exceeds source-size bound')
        for member in files:
            name=member.filename;parts=Path(name).parts
            if (name.startswith('/') or '\\' in name or any(p in ('..','.') for p in parts)
                    or member.file_size>2*1024**2 or stat.S_ISLNK(member.external_attr>>16)
                    or hashlib.sha256(archive.read(member)).hexdigest()!=CORE_FILES[name]):
                raise ValueError('Unsafe or changed core ZIP source member')


def extract_core(path,job):
    verify_core(path);destination=job/'core';destination.mkdir(mode=0o700)
    with zipfile.ZipFile(path) as archive:
        for name in CORE_FILES:
            target=destination/name;target.parent.mkdir(mode=0o700,parents=True,exist_ok=True)
            with target.open('xb') as handle:handle.write(archive.read(name))


def text_program(weights,request,job):
    quoted=json.dumps(str(weights))
    lines=['fn main() {',' text = load_text_encoder('+quoted+', family = "wan2", params_backend = "cpu", t5_path = '+quoted+')']
    for name,prompt in [('positive',request['prompt']),('negative',NEGATIVE)]:
        lines+=[' '+name+' = encode_prompt(text, '+json.dumps(prompt)+', width = 384, height = 512)',
                ' tensor::save('+json.dumps(str(job/(name+'.npy')))+', '+name+'.crossattn)']
    return '\n'.join(lines+[' return {}','}'])+'\n'


def run_stage(command,job,name,deadline,structured=True):
    events=queue.Queue(maxsize=8);stop=threading.Event();error=None
    with (job/(name+'.log')).open('x') as log:
        child=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=log,text=True)
        def read():
            while not stop.is_set():
                line=child.stdout.readline(4097) if structured else child.stdout.read(4096)
                while not stop.is_set():
                    try:events.put(line,timeout=.1);break
                    except queue.Full:pass
                if not line:break
        thread=threading.Thread(target=read,daemon=True);thread.start();last=time.monotonic()
        try:
            while True:
                if time.monotonic()>deadline:raise TimeoutError('One-to-All exceeded its bounded89minute job deadline')
                try:line=events.get(timeout=.5)
                except queue.Empty:
                    if time.monotonic()-last>10:emit(progress='One-to-All '+name+' working on Metal');last=time.monotonic()
                    continue
                if not line:break
                if not structured:log.write(line);continue
                if len(line)>4096:raise ValueError('Stage returned oversized progress event')
                event=json.loads(line)
                if not isinstance(event,dict):raise ValueError('Stage returned invalid progress protocol')
                if isinstance(event.get('error'),str):error=event['error'][:1600]
                if isinstance(event.get('progress'),str):emit(progress=event['progress'][:512]);last=time.monotonic()
            status=child.wait(timeout=max(.1,min(30,deadline-time.monotonic())))
            if status or error:raise RuntimeError(error or 'One-to-All '+name+' failed; see owned job log')
        finally:
            stop.set()
            if child.poll() is None:
                child.terminate()
                try:child.wait(timeout=5)
                except subprocess.TimeoutExpired:child.kill();child.wait(timeout=5)
            child.stdout.close()


def prepare_job(library,job,request):
    """Authenticated snapshot/PTS/codec-only admission API; never starts inference.

    The source owner may inspect media.json and run the real pose stage against
    this same owned job before admitting sampling. It never emits a result.
    """
    library,job=Path(library),Path(job)
    validate_request(request) # No job files, model loading or child process before structural/source admission.
    if job.exists() or job.is_symlink() or not job.is_absolute() or job.resolve()!=job:raise ValueError('One-to-All requires a fresh canonical owned job directory')
    media=load_media_helper();core=Path(__file__).resolve().with_name('one_to_all_core.zip')
    verify_core(core);verify_dependencies(library)
    fast=runtime_python(library,True);normal=runtime_python(library,False)
    runtimes={'pose_sample':check_runtime(fast,True,media),'vae':check_runtime(normal,False,media)}
    ffmpeg=next((p for p in [Path('/opt/homebrew/bin/ffmpeg'),Path('/usr/local/bin/ffmpeg')] if p.is_file() and p.with_name('ffprobe').is_file()),None)
    if ffmpeg is None:raise ValueError('Qualified local FFmpeg/FFprobe are required')
    ffmpeg=ffmpeg.resolve(strict=True);ffprobe=ffmpeg.with_name('ffprobe')
    if not ffprobe.is_file():
        # Homebrew resolves ffmpeg into its versioned bin; require paired codec.
        raise ValueError('FFmpeg must have its paired FFprobe in the same canonical bin')
    codec_versions={k:media.capture([str(v),'-version'],timeout=10,max_bytes=65536).decode(errors='replace').splitlines()[0] for k,v in [('ffmpeg',ffmpeg),('ffprobe',ffprobe)]}
    job.mkdir(mode=0o700);started=time.monotonic();deadline=started+TIMEOUT_SECONDS
    (job/'request.json').write_text(json.dumps(request,indent=2)+'\n')
    extract_core(core,job)
    emit(progress='One-to-All snapshotting originals and selecting physical source PTS')
    prepared=media.prepare_media(request,job,ffmpeg)
    return dict(library=library,job=job,request=request,fast=fast,normal=normal,
                runtimes=runtimes,codec_versions=codec_versions,ffmpeg=ffmpeg,
                media=prepared,started=started,deadline=deadline)


def run(library,job,request):
    context=prepare_job(library,job,request)
    fast,normal=context['fast'],context['normal'];ffmpeg=context['ffmpeg']
    media=load_media_helper();ffprobe=ffmpeg.with_name('ffprobe')
    deadline,started=context['deadline'],context['started']
    stage=Path(__file__).resolve().with_name('one_to_all_stage.py')
    os.environ.update(PYTORCH_ENABLE_MPS_FALLBACK='0',HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1',GGML_METAL_NO_RESIDENCY='1',
                      PYTORCH_MPS_HIGH_WATERMARK_RATIO='.75',PYTORCH_MPS_LOW_WATERMARK_RATIO='.5',PYTHONDONTWRITEBYTECODE='1')
    run_stage([str(fast),'-I','-B',str(stage),'pose',str(library),str(job)],job,'pose',deadline)
    script=job/'encode-text.dgl';script.write_text(text_program(library/'models/wan2.1-vace-1.3b-pilot/umt5/umt5-xxl-encoder-Q4_K_M.gguf',request,job))
    run_stage([str(library/'runtime/stable-diffusion.cpp-f036d77/bin/sd-cli'),'-M','dgl','--script',str(script),'--backend','MTL0','--params-backend','cpu','--max-vram','12'],job,'text',deadline,False)
    for name,python in [('encode',normal),('sample',fast),('decode',normal)]:
        run_stage([str(python),'-I','-B',str(stage),name,str(library),str(job)],job,name,deadline)
    result=job/'result.mp4'
    if result.is_symlink() or not result.is_file() or not 32<=result.stat().st_size<=256*1024**2:raise ValueError('One-to-All produced no bounded result movie')
    info=json.loads(media.capture([str(ffprobe),'-v','error','-select_streams','v:0','-count_frames','-show_entries','stream=width,height,nb_read_frames,r_frame_rate','-of','json',str(result)],timeout=30,max_bytes=65536))['streams'][0]
    from fractions import Fraction
    if (info['width'],info['height'],int(info['nb_read_frames']))!=(384,512,25) or Fraction(info['r_frame_rate'])!=24:raise ValueError('One-to-All result dimensions, count or frame rate differ from recipe')
    receipt=dict(provider=PROVIDER,request=request,media=context['media'],dependencies=PINS,core_sha256=CORE_SHA,core_files=CORE_FILES,media_helper_sha256=MEDIA_SHA,
                 runtimes=context['runtimes'],codec_versions=context['codec_versions'],sha256=digest(result),seconds=time.monotonic()-started,
                 steps=30,flow_shift=7,image_cfg=2.5,pose_cfg=1.5,case1=False,
                 cpu_work='Scalar geometry/schedule, file and weight I/O, exact PTS selection, codec decode/encode and byte storage copies only',
                 precision='Q4_K_M UMT5 Metal; FP32 wholebody Metal; FP32 VAE encoding/BF16 decoding; BF16 trained transformer with upstreamFP32 operations',
                 scope='Bounded raw-motion/reference pilot; no author ONNX identity or general animation quality claim')
    (job/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n');emit(result=dict(file='result.mp4',provider=PROVIDER))


if __name__=='__main__':
    try:
        if len(sys.argv)!=3:raise ValueError('Expected canonical LIBRARY and fresh JOB arguments')
        raw=sys.stdin.buffer.readline(65537)
        if len(raw)>65536:raise ValueError('One-to-All request exceeds64KiB')
        run(Path(sys.argv[1]),Path(sys.argv[2]),json.loads(raw))
    except Exception as error:
        emit(error=str(error)[:1800]);sys.exit(1)
