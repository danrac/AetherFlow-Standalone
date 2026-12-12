"""AetherFlow language protocol v1. Bundled code only; strictly local inference."""
import os
os.environ['HF_HUB_OFFLINE']='1'
os.environ['TRANSFORMERS_OFFLINE']='1'
os.environ['HF_HUB_DISABLE_TELEMETRY']='1'
import sys,json,math
# Frozen Windows console builds otherwise inherit the legacy ANSI code page.
# The language protocol is UTF-8 on every platform, independent of locale and
# PYTHONUTF8/PYTHONIOENCODING (which the frozen interpreter may ignore).
for stream in (sys.stdout,sys.stderr):
    if hasattr(stream,'reconfigure'):
        stream.reconfigure(encoding='utf-8',errors='strict',newline='\n')
from pathlib import Path

def emit(value):
    print(json.dumps(value,ensure_ascii=False,allow_nan=False),flush=True)

def native_path(path):
    name = os.fspath(path)
    if sys.platform != 'win32':
        return name
    # Native libraries can join paths with "/", which Windows disallows under
    # the verbatim prefix. Studio hands the worker a validated canonical path.
    if name.startswith('\\\\?\\UNC\\'):
        return '\\\\' + name[8:]
    if name.startswith('\\\\?\\') and name[4:5].isalpha() and name[5:7] == ':\\':
        return name[4:]
    return name

def windows_audio_region(path,start_ms,end_ms):
    """Decode local media through bundled PyAV; no external executable lookup.

    Codec I/O is CPU work. Sample timestamps preserve delayed audio and trim the
    requested source interval before the existing CPU text-inference boundary.
    """
    import av,numpy as np
    count=(end_ms-start_ms)*16
    result=np.zeros(count,dtype=np.float32)
    copied=0
    with av.open(native_path(path),mode='r') as container:
        stream=next(iter(container.streams.audio),None)
        if stream is None: raise ValueError('Media source has no audio stream')
        stream.thread_count=2
        origin=(container.start_time or 0)/av.time_base
        if start_ms:
            container.seek(round((origin+start_ms/1000)*av.time_base),backward=True)
        resampler=av.AudioResampler(format='fltp',layout='mono',rate=16000)
        def append(frame):
            nonlocal copied
            if frame.pts is None or frame.time_base is None:
                raise ValueError('Decoded audio has no usable sample timestamps')
            at=round((float(frame.pts*frame.time_base)-origin)*16000)-start_ms*16
            samples=frame.to_ndarray().reshape(-1)
            left=max(0,at);right=min(count,at+len(samples))
            if right>left:
                values=samples[left-at:right-at]
                if not np.isfinite(values).all(): raise ValueError('Decoded audio contains invalid samples')
                result[left:right]=values;copied+=right-left
            return at>=count
        done=False
        for decoded in container.decode(stream):
            for frame in resampler.resample(decoded):
                if append(frame):done=True;break
            if done:break
        if not done:
            for frame in resampler.resample(None):append(frame)
    if not copied: raise ValueError('No audio in source range')
    return result

def audio_region(path,start_ms,end_ms):
    import numpy as np,subprocess,wave
    if not Path(path).is_file(): raise ValueError('Local audio/video file missing')
    if not (0<=start_ms<end_ms<=86400000 and end_ms-start_ms<=120000):
        raise ValueError('Choose a source range of at most 120 seconds')
    if sys.platform=='darwin':
        helper=Path(sys.argv[1]).parent/'afs-movie'
        process=subprocess.run([str(helper),'speech-pcm',path,str(start_ms),str(end_ms)],capture_output=True,timeout=120)
        if process.returncode: raise ValueError(process.stderr.decode(errors='replace')[:2048])
        if len(process.stdout)!=(end_ms-start_ms)*16*4: raise ValueError('Invalid native audio response')
        return np.frombuffer(process.stdout,dtype='<f4').copy()
    if sys.platform=='win32':
        return windows_audio_region(path,start_ms,end_ms)
    # The source-only non-Mac/non-Windows reference path accepts PCM WAV.
    with wave.open(path,'rb') as source:
        if source.getframerate()!=16000 or source.getnchannels()!=1 or source.getsampwidth()!=2:
            raise ValueError('This platform currently requires 16 kHz mono PCM16 WAV')
        source.setpos(start_ms*16);data=source.readframes((end_ms-start_ms)*16)
        if not data: raise ValueError('No audio in source range')
        return np.frombuffer(data,dtype='<i2').astype(np.float32)/32768.

def run(req,root):
    if req.get('version')!=1: raise ValueError('Unsupported language request')
    mode=req['operation']
    if mode=='transcribe':
        import onnxruntime
        onnxruntime.disable_telemetry_events()
        from faster_whisper import WhisperModel
        import faster_whisper.vad as vad
        # Model weights are downloaded separately from the model-free runtime.
        whisper_root=native_path(root/'whisper-tiny')
        vad.get_assets_path=lambda: whisper_root
        audio=audio_region(req['path'],req['start_ms'],req['end_ms'])
        emit({'progress':'Loading speech model · CPU int8'})
        model=WhisperModel(whisper_root,device='cpu',compute_type='int8',cpu_threads=4,local_files_only=True)
        segments,info=model.transcribe(audio,language=req.get('language') or None,task='transcribe',beam_size=5,word_timestamps=True,condition_on_previous_text=False,vad_filter=True,vad_parameters={'speech_pad_ms':80,'min_silence_duration_ms':350})
        cues=[];words=[]
        for segment in segments:
            text=segment.text.strip()
            if not text: continue
            start=round(segment.start*1000)+req['destination_ms'];end=round(segment.end*1000)+req['destination_ms']
            if end<=start: continue
            if cues and start<cues[-1]['end_ms']: raise ValueError('Overlapping speech timestamps; no captions applied')
            cues.append({'id':f'cue-{len(cues)+1}','start_ms':start,'end_ms':end,'text':text})
            words.extend({'text':w.word.strip(),'start_ms':round(w.start*1000)+req['destination_ms'],'end_ms':round(w.end*1000)+req['destination_ms']} for w in (segment.words or []))
            if len(cues)>64: raise ValueError('More than 64 cues; choose a shorter range')
            emit({'progress':f'Transcribed {len(cues)} segments'})
        if not cues: raise ValueError('No speech detected; existing captions unchanged')
        return {'cues':cues,'words':words,'language':info.language,'model':'Systran/faster-whisper-tiny@d90ca5fe260221311c53c58e660288d3deb8d356'}
    if mode=='translate':
        import ctranslate2,sentencepiece as sp
        if req.get('language')!='en': raise ValueError('This package translates English to Spanish only')
        opus_root=root/'opus-en-es'
        source=sp.SentencePieceProcessor(model_file=native_path(opus_root/'source.spm'))
        target=sp.SentencePieceProcessor(model_file=native_path(opus_root/'target.spm'))
        model=ctranslate2.Translator(native_path(opus_root),device='cpu',compute_type='int8',inter_threads=1,intra_threads=4)
        cues=req['cues']
        if not 0<len(cues)<=64: raise ValueError('Expected 1–64 captions')
        out=[]
        for cue in cues:
            tokens=source.encode(cue['text'],out_type=str)
            if len(tokens)>400: raise ValueError('A caption is too long for translation; split it first')
            result=model.translate_batch([tokens+['</s>']],beam_size=5,max_decoding_length=512)[0]
            text=target.decode([t for t in result.hypotheses[0] if t!='</s>'])
            if not text.strip(): raise ValueError('Empty translation; existing captions unchanged')
            out.append(dict(cue,text=text))
            emit({'progress':f'Translated {len(out)} / {len(cues)} captions'})
        return {'cues':out,'words':[],'language':'es','model':'Helsinki-NLP/Tatoeba-eng-spa@opus-2021-02-19/int8'}
    raise ValueError('Unsupported language operation')

if __name__=='__main__':
    import multiprocessing
    multiprocessing.freeze_support()
    try:
        if len(sys.argv)==4 and sys.argv[1]=='--prepare-opus':
            from prepare_opus import prepare
            emit({'prepared':prepare(sys.argv[2],sys.argv[3])});sys.exit(0)
        raw=sys.stdin.buffer.readline(1048577)
        if len(raw)>1048576: raise ValueError('Request exceeds 1 MiB')
        root=Path(sys.argv[1]).resolve()
        emit({'result':run(json.loads(raw),root)})
    except Exception as e:
        emit({'error':str(e)[:2048]});sys.exit(1)
