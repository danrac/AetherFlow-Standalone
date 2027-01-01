"""Network-denied coordinator for the local FastMetal 5B WAN model."""
import json,sys,time,subprocess,importlib.metadata
from pathlib import Path
sys.path.insert(0,str(Path(__file__).resolve().parent))
from wan_node_worker import digest,emit,run_stage,text_program
PINS = {'runtime/stable-diffusion.cpp-f036d77/bin/sd-cli': 'a577595f0a29b0512e840ebb9e45a94b77e0674c1d34197dcf3398c7c6dbf21b', 'models/wan2.1-vace-1.3b-pilot/umt5/umt5-xxl-encoder-Q4_K_M.gguf': '17cf97a5bbbc60a646d6105b832b6f657ce904a8a1ad970e4b59df0c67584a40', 'models/fastmetal-5b-qad-pilot/mlx_dit.safetensors': '652c322e954046dfea2fe5e5e239c2284ee5d8bcd18d40ed57d9c6cdf95b930a', 'models/fastmetal-5b-qad-pilot/vae/diffusion_pytorch_model.safetensors': '62cd18f19438e35b32ac63020e2852f566e9b02f46b6cdbd87972a356e3c6f4b', 'models/fastmetal-5b-qad-pilot/mlx_dit.json': '5a81c62200a949d9fa2b277f16d47c5793c3b31defb7b5c058e9fe82ed0b6d5a', 'models/fastmetal-5b-qad-pilot/vae/config.json': 'd996c340fe9a7df5d7371f76a7d8d6956f6c98256080074d8434fa5eeac11360'}
FILE_SIZES = {'runtime/stable-diffusion.cpp-f036d77/bin/sd-cli': 60145784, 'models/wan2.1-vace-1.3b-pilot/umt5/umt5-xxl-encoder-Q4_K_M.gguf': 3655145312, 'models/fastmetal-5b-qad-pilot/mlx_dit.safetensors': 5314678720, 'models/fastmetal-5b-qad-pilot/vae/diffusion_pytorch_model.safetensors': 2818777808, 'models/fastmetal-5b-qad-pilot/mlx_dit.json': 31940, 'models/fastmetal-5b-qad-pilot/vae/config.json': 1701}
CORE_SHA256 = '956ce719fe5acff958819e80630f952a67a381509852214e7c45d1d89bd624cb'
SHAPES = {(416,256):65,(640,384):49,(832,480):33}
def frame_limit(width,height):
    if (type(width) is not int or type(height) is not int or not 128<=width<=832 or not 128<=height<=832 or width%32 or height%32 or width*height>832*480):return None
    pixels=width*height
    return 65 if pixels<=416*256 else 49 if pixels<=640*384 else 33
PROVIDER = 'FastMetal WAN 2.2 5B / MLX / trained 3-step / full Wan VAE (experimental)'
VERSIONS = {'torch':'2.15.0','mlx':'0.32.5','diffusers':'0.38.0','transformers':'4.57.6','safetensors':'0.8.0','accelerate':'1.14.0','psutil':'7.2.2','numpy':'1.26.4','Pillow':'11.3.0'}
def validate_request(request):
    if set(request) not in ({'prompt','seed','width','height','video'},{'prompt','seed','width','height','video','image'}):raise ValueError('Invalid FastMetal request fields')
    if not isinstance(request['prompt'],str) or not request['prompt'].strip() or len(request['prompt'])>4096:raise ValueError('Enter a prompt of at most 4096 characters')
    for key in ['seed','width','height']:
        if type(request[key]) is not int:raise ValueError('FastMetal numeric settings must be integers')
    if not 0<=request['seed']<=2**32-1:raise ValueError('FastMetal seed is outside uint32 range')
    limit=frame_limit(request['width'],request['height']);video=request['video']
    if not limit or not isinstance(video,dict) or set(video)!={'frames','fps'}:raise ValueError('FastMetal dimensions must be 128–832 pixels per side, multiples of 32, at most 399,360 pixels; choose a supported video length')
    if type(video['frames']) is not int or type(video['fps']) is not int or video['fps'] not in [12,24] or not 9<=video['frames']<=limit or (video['frames']-1)%4:raise ValueError('Unsupported FastMetal frame count or frame rate')
    if 'image' in request:
        image=request['image']
        if not isinstance(image,dict) or set(image)!={'file','sha256'} or image['file']!='starting-image.png' or not isinstance(image['sha256'],str) or len(image['sha256'])!=64 or any(c not in '0123456789abcdef' for c in image['sha256']):raise ValueError('Invalid image conditioning reference')
    return request

def require_versions():
    if sys.version_info[:2]!=(3,12):raise RuntimeError('FastMetal requires Python 3.12')
    for name,expected in VERSIONS.items():
        if importlib.metadata.version(name).split('+')[0]!=expected:raise RuntimeError('FastMetal runtime changed: '+name)

def verified_file(library,name):
    path=library/name
    if path.resolve(strict=True)!=path or not path.is_file() or path.stat().st_size!=FILE_SIZES[name] or digest(path)!=PINS[name]:raise ValueError('FastMetal dependency changed: '+name)
    return path

def load_array(path,shape):
    import numpy as np
    if path.is_symlink() or not path.is_file() or path.stat().st_size>32*1024*1024:raise ValueError('Invalid FastMetal intermediate file')
    value=np.load(path,allow_pickle=False)
    if tuple(value.shape)!=tuple(shape) or value.dtype!=np.float32 or not np.isfinite(value).all():raise ValueError('Invalid FastMetal intermediate shape or values')
    return value

def image_payload(output,request):
    import hashlib,struct
    if 'image' not in request:raise ValueError('No conditioning image')
    path=output/'starting-image.png'
    if path.is_symlink() or path.resolve(strict=True)!=path or not path.is_file():raise ValueError('Invalid conditioning image path')
    with path.open('rb') as stream:data=stream.read(16*1024*1024+1)
    if not 32<=len(data)<=16*1024*1024 or hashlib.sha256(data).hexdigest()!=request['image']['sha256'] or data[:8]!=b'\x89PNG\r\n\x1a\n' or data[12:16]!=b'IHDR':raise ValueError('Conditioning PNG changed or is invalid')
    if struct.unpack('>II',data[16:24])!=(request['width'],request['height']):raise ValueError('Conditioning image must match the selected output resolution')
    return data

def runtime_python(library):
    runtime=library/'runtime/wan-fastmetal-mlx/venv'
    if runtime.resolve(strict=True)!=runtime or not (runtime/'pyvenv.cfg').is_file() or not (runtime/'bin/python').is_file():raise ValueError('The qualified local FastMetal Python runtime is missing')
    return runtime/'bin/python'

def run(library,output,request):
    started=time.monotonic();validate_request(request)
    if library.resolve(strict=True)!=library or not library.is_absolute():raise ValueError('Choose a canonical model library')
    if output.is_symlink() or not output.is_absolute() or output.resolve()!=output:raise ValueError('Choose a canonical FastMetal scratch directory')
    if 'image' in request:
        if not output.is_dir() or {p.name for p in output.iterdir()}!={'starting-image.png'}:raise ValueError('Choose a new scratch directory containing only its conditioning image')
        image_payload(output,request)
    elif output.exists():raise ValueError('Choose a new FastMetal scratch directory')
    for name in PINS:
        emit(progress='FastMetal · verifying '+Path(name).name);verified_file(library,name)
    python=runtime_python(library);ffmpeg=next((p for p in [Path('/opt/homebrew/bin/ffmpeg'),Path('/usr/local/bin/ffmpeg')] if p.is_file() and p.with_name('ffprobe').is_file()),None)
    if ffmpeg is None:raise ValueError('Install FFmpeg and FFprobe for local video encoding')
    if 'image' not in request:output.mkdir()
    (output/'request.json').write_text(json.dumps(request)+'\n');root=Path(__file__).resolve().parent;deadline=started+89*60
    sample=[str(python),'-I','-B',str(root/'wan_fastmetal_sample.py')]
    run_stage(sample+['preflight',str(library),str(output)],output,'preflight',deadline)
    if 'image' in request:
        run_stage([str(python),'-I','-B',str(root/'wan_fastmetal_encode.py'),str(library),str(output)],output,'image-encode',deadline)
    import os
    os.environ['GGML_METAL_NO_RESIDENCY']='1'
    cli=library/next(n for n in PINS if n.endswith('sd-cli'));text=library/next(n for n in PINS if n.endswith('.gguf'))
    program=output/'encode-text.dgl';program.write_text(text_program(text,request,output))
    run_stage([str(cli),'-M','dgl','--script',str(program),'--backend','MTL0','--params-backend','cpu','--max-vram','12'],output,'text-encoding',deadline,structured=False)
    run_stage(sample+['sample',str(library),str(output)],output,'sample',deadline)
    run_stage([str(python),'-I','-B',str(root/'wan_fastmetal_decode.py'),str(library),str(output),str(ffmpeg)],output,'decode',deadline)
    result=output/'result.mp4'
    if result.is_symlink() or not result.is_file() or not 32<=result.stat().st_size<=256*1024*1024:raise ValueError('FastMetal returned no valid bounded MP4')
    probe=subprocess.run([str(ffmpeg.with_name('ffprobe')),'-v','error','-count_frames','-select_streams','v:0','-show_entries','stream=width,height,nb_read_frames,r_frame_rate','-of','json',str(result)],check=True,capture_output=True,text=True,timeout=30)
    info=json.loads(probe.stdout)['streams'][0];num,den=map(int,info['r_frame_rate'].split('/'))
    if (info['width'],info['height'],int(info['nb_read_frames']))!=(request['width'],request['height'],request['video']['frames']) or num!=den*request['video']['fps']:raise ValueError('FastMetal output dimensions, frame count or FPS differ from request')
    (output/'receipt.json').write_text(json.dumps(dict(provider=PROVIDER,request=request,seconds=time.monotonic()-started,steps=3,flow_shift=5,guidance='distilled conditional',sha256=digest(result),dependencies=PINS,core_sha256=CORE_SHA256,remote_inference=False,image_conditioning=request.get('image'),cpu_work='scalar schedule lookup, positional geometry, array admission, weight/file and codec I/O'),indent=2)+'\n')
    emit(result=dict(file='result.mp4',provider=PROVIDER))

if __name__=='__main__':
    try:
        raw=sys.stdin.buffer.readline(65537)
        if len(raw)>65536:raise ValueError('FastMetal request too large')
        run(Path(sys.argv[1]),Path(sys.argv[2]),json.loads(raw))
    except Exception as error:
        emit(error=str(error)[:1800]);sys.exit(1)
