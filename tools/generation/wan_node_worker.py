"""Offline WAN quality job coordinator. All inference children share the job group."""
import hashlib
import json
import os
from pathlib import Path
import queue
import subprocess
import sys
import threading
import time

PINS = {
    'runtime/stable-diffusion.cpp-f036d77/bin/sd-cli': 'a577595f0a29b0512e840ebb9e45a94b77e0674c1d34197dcf3398c7c6dbf21b',
    'models/wan2.1-vace-1.3b-pilot/vace-fp16/split_files/diffusion_models/wan2.1_vace_1.3B_fp16.safetensors': '640ccc0577e6a5d4bb15cd91b11b699ef914fc55f126c5a1c544e152130784f2',
    'models/wan2.1-vace-1.3b-pilot/umt5/umt5-xxl-encoder-Q4_K_M.gguf': '17cf97a5bbbc60a646d6105b832b6f657ce904a8a1ad970e4b59df0c67584a40',
    'models/wan2.1-vace-1.3b-pilot/vae/split_files/vae/wan_2.1_vae.safetensors': '2fc39d31359a4b0a64f55876d8ff7fa8d780956ae2cb13463b0223e15148976b',
}
SHAPES = {(128, 128): 65, (416, 240): 65, (640, 368): 49, (832, 480): 33}
def frame_limit(width, height):
    if (type(width) is not int or type(height) is not int
            or not 128 <= width <= 832 or not 128 <= height <= 832
            or width % 16 or height % 16 or width * height > 832 * 480):
        return None
    pixels = width * height
    return 65 if pixels <= 416 * 240 else 49 if pixels <= 640 * 368 else 33


STEPS = 30
TIMEOUT_SECONDS = 89 * 60
NEGATIVE = 'abstract, blurry, distorted, oversaturated, neon colors, cartoon, painting, text, watermark, flicker, camera movement'
PROVIDER = 'WAN 2.1 VACE 1.3B / UniPC 30 / full-frame VAE / native MPS 2.15 (experimental)'


def emit(**event):
    print(json.dumps(event), flush=True)


def validate_request(request):
    if not isinstance(request, dict):
        raise ValueError('Invalid WAN request')
    prompt = request.get('prompt')
    if not isinstance(prompt, str) or not prompt.strip() or len(prompt.encode()) > 4096:
        raise ValueError('Enter a WAN prompt (up to 4096 UTF-8 bytes)')
    width, height = request.get('width'), request.get('height')
    maximum_frames = frame_limit(width, height)
    if maximum_frames is None:
        raise ValueError('WAN dimensions must be 128–832 pixels per side, multiples of 16, at most 399,360 pixels')
    seed = request.get('seed')
    if type(seed) is not int or not 0 <= seed <= 4294967295:
        raise ValueError('Invalid WAN seed')
    video = request.get('video')
    if not isinstance(video, dict) or set(video) != {'frames', 'fps'}:
        raise ValueError('Missing WAN clip settings')
    frames, fps = video['frames'], video['fps']
    if type(frames) is not int or frames < 9 or frames > maximum_frames or (frames - 1) % 4:
        raise ValueError('Choose a supported video length for this resolution')
    if type(fps) is not int or fps not in (12, 24):
        raise ValueError('Choose 12 or 24 fps')
    return request


def digest(path):
    value = hashlib.sha256()
    with path.open('rb') as stream:
        for chunk in iter(lambda: stream.read(8 * 1024 * 1024), b''):
            value.update(chunk)
    return value.hexdigest()


def verified_files(library):
    if not library.is_absolute() or library.resolve(strict=True) != library or not library.is_dir():
        raise ValueError('Choose an existing canonical model library')
    files = []
    for name, expected in PINS.items():
        path = library / name
        if path.resolve(strict=True) != path or not path.is_file():
            raise ValueError('WAN dependency missing or redirected: ' + name)
        emit(progress='Verifying WAN dependency: ' + path.name)
        if digest(path) != expected:
            raise ValueError('WAN dependency fingerprint changed: ' + path.name)
        files.append(path)
    return files


def runtime_python(library, fast=False):
    runtime = library / ('runtime/wan-quality-fast-mps/venv' if fast else 'runtime/wan-lora-mps-pilot/venv')
    if runtime.resolve(strict=True) != runtime or not (runtime / 'pyvenv.cfg').is_file():
        raise ValueError('The installed WAN Python runtime is unavailable or redirected')
    python = runtime / 'bin/python'
    if not python.is_file():
        raise ValueError('The installed WAN Python runtime is missing Python')
    return python


def text_program(text, request, output):
    # JSON quoting keeps prompt text inert inside the DGL string literal.
    text = json.dumps(str(text))
    lines = ['fn main() {', ' text = load_text_encoder(' + text + ', family = "wan2", params_backend = "cpu", t5_path = ' + text + ')']
    for name, prompt in [('positive', request['prompt']), ('negative', NEGATIVE)]:
        lines += [' ' + name + ' = encode_prompt(text, ' + json.dumps(prompt) + ', width = ' + str(request['width']) + ', height = ' + str(request['height']) + ')',
                  ' tensor::save(' + json.dumps(str(output / (name + '.npy'))) + ', ' + name + '.crossattn)']
    return '\n'.join(lines + [' return {}', '}']) + '\n'


def run_stage(command, output, name, deadline, structured=True):
    """Stream bounded progress without moving children out of the cancellable group."""
    events = queue.Queue(maxsize=16)
    error_text = ''
    with (output / (name + '.log')).open('w') as log:
        child = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=log, text=True)
        def read():
            try:
                for line in iter(lambda: child.stdout.readline(4097) if structured else child.stdout.read(4096), ''):
                    if structured and len(line) > 4096:
                        events.put({'error': 'WAN stage returned an oversized progress line'})
                        break
                    if structured:
                        try:
                            events.put(json.loads(line))
                        except ValueError:
                            events.put({'error': 'WAN stage returned invalid progress'})
                    else:
                        log.write(line)
                events.put(None)
            except (OSError, ValueError):
                events.put(None)
        thread = threading.Thread(target=read, daemon=True)
        thread.start()
        last_progress = 0.0
        last_message = "WAN · " + name.replace("-", " ")
        try:
            ended = False
            while not ended:
                if time.monotonic() > deadline:
                    raise TimeoutError('WAN exceeded its 89-minute limit; try a shorter clip or smaller resolution')
                try:
                    event = events.get(timeout=1)
                    if event is None:
                        ended = True
                    elif event.get('error'):
                        error_text = str(event['error'])[:1600]
                    elif isinstance(event.get('progress'), str):
                        last_message = event['progress'][:512]
                        emit(progress=last_message)
                        last_progress = time.monotonic()
                except queue.Empty:
                    pass
                if time.monotonic() - last_progress > 10:
                    emit(progress=last_message + ' · working on Metal')
                    last_progress = time.monotonic()
            remaining = max(1, min(30, deadline - time.monotonic()))
            status = child.wait(timeout=remaining)
            if status or error_text:
                log.flush()
                tail = (output / (name + '.log')).read_text(errors='replace')[-1400:]
                raise RuntimeError(error_text or 'WAN ' + name + ' failed: ' + tail)
        finally:
            if child.poll() is None:
                child.terminate()
                try:
                    child.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    child.kill()
                    child.wait()
            child.stdout.close()


def run(library, output, request):
    validate_request(request)
    if output.exists() or output.is_symlink() or not output.is_absolute() or output.resolve() != output:
        raise ValueError('WAN output must be a new canonical scratch directory')
    files = verified_files(library)
    python = runtime_python(library)
    fast_python = runtime_python(library, fast=True)
    ffmpeg = next((p for p in (Path('/opt/homebrew/bin/ffmpeg'), Path('/usr/local/bin/ffmpeg')) if p.is_file() and p.with_name('ffprobe').is_file()), None)
    if ffmpeg is None:
        raise ValueError('Install FFmpeg and FFprobe to encode WAN video')
    output.mkdir(mode=0o700)
    output.joinpath('request.json').write_text(json.dumps(request) + '\n')
    worker = Path(__file__).resolve().with_name('wan_quality_worker.py')
    started = time.monotonic()
    deadline = started + TIMEOUT_SECONDS
    arguments = [str(python), '-I', '-B', str(worker)]
    fast_arguments = [str(fast_python), '-I', '-B', str(worker)]
    for stage, executable in [('preflight', arguments), ('preflight-fast', fast_arguments)]:
        run_stage(executable + [stage, str(library), str(output)], output, stage, deadline)
    # The inherited network-denied sandbox covers sd-cli and all Python stages.
    os.environ.update(GGML_METAL_NO_RESIDENCY='1')
    output.joinpath('encode-text.dgl').write_text(text_program(files[2], request, output))
    run_stage([str(files[0]), '-M', 'dgl', '--script', str(output / 'encode-text.dgl'), '--backend', 'MTL0', '--params-backend', 'cpu', '--max-vram', '12'], output, 'text-encoding', deadline, structured=False)
    for stage in ['encode', 'sample', 'decode']:
        executable = fast_arguments if stage == 'sample' else arguments
        run_stage(executable + [stage, str(library), str(output), str(ffmpeg)], output, stage, deadline)
    result = output / 'result.mp4'
    if not result.is_file() or result.is_symlink() or not 32 <= result.stat().st_size <= 256 * 1024 * 1024:
        raise ValueError('WAN returned no valid bounded MP4')
    metadata = subprocess.run([str(ffmpeg.with_name('ffprobe')), '-v', 'error', '-select_streams', 'v:0', '-count_frames', '-show_entries', 'stream=width,height,nb_read_frames,r_frame_rate', '-of', 'json', str(result)], capture_output=True, text=True, timeout=30, check=True)
    info = json.loads(metadata.stdout)['streams'][0]
    if (info['width'], info['height'], int(info['nb_read_frames'])) != (request['width'], request['height'], request['video']['frames']):
        raise ValueError('WAN MP4 dimensions or frame count differ from the request')
    numerator, denominator = map(int, info['r_frame_rate'].split('/'))
    if numerator != request['video']['fps'] * denominator:
        raise ValueError('WAN MP4 frame rate differs from the request')
    receipt = dict(provider=PROVIDER, request=request, steps=STEPS, guidance=5, flow_shift=3, seconds=time.monotonic()-started, sha256=digest(result), dependencies=PINS, sampling_runtime='PyTorch 2.15.0 native MPS; VAE and initial RNG remain 2.5.1', cpu_work='bounded UniPC scalar coefficient solves, file/weight I/O, codec I/O')
    (output / 'receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
    emit(result=dict(file='result.mp4', provider=PROVIDER))


if __name__ == '__main__':
    try:
        raw = sys.stdin.buffer.readline(65537)
        if len(raw) > 65536:
            raise ValueError('WAN request too large')
        run(Path(sys.argv[1]), Path(sys.argv[2]), json.loads(raw))
    except Exception as error:
        emit(error=str(error)[:1800])
        sys.exit(1)
