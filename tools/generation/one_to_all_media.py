"""Bounded original-media snapshots, exact rational PTS selection and codec I/O.

No pixel resize, normalization, composition or inference is implemented here.
Fractions in media.json are canonical 'numerator/denominator' strings.
"""
import bisect
from fractions import Fraction
import hashlib
import json
import os
from pathlib import Path
import queue
import shutil
import stat
import subprocess
import threading
import time

MAX_VIDEO_BYTES=2*1024**3
MAX_IMAGE_BYTES=64*1024**2
MAX_FRAMES=216001


def identity(value):
    return dict(bytes=value.st_size,modified_ns=value.st_mtime_ns,device=value.st_dev,inode=value.st_ino)


def canonical_file(path):
    path=Path(path)
    if not path.is_absolute() or path.resolve(strict=True)!=path or not stat.S_ISREG(path.lstat().st_mode):
        raise ValueError('Media must be a canonical regular file without redirected paths')
    return path


def snapshot(source,destination):
    """Snapshot through one O_NOFOLLOW descriptor and rehash its unchanged source."""
    path=canonical_file(source['path']);destination=Path(destination)
    limit=MAX_VIDEO_BYTES if source['kind']=='video' else MAX_IMAGE_BYTES
    descriptor=os.open(path,os.O_RDONLY|os.O_NOFOLLOW)
    created=False
    try:
        before=os.fstat(descriptor)
        if not stat.S_ISREG(before.st_mode) or not 0<before.st_size<=limit or identity(before)!=source['identity']:
            raise ValueError('Original media changed since request admission')
        output=os.open(destination,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
        created=True
        try:
            first=hashlib.sha256();count=0
            while True:
                data=os.read(descriptor,1024**2)
                if not data:break
                count+=len(data)
                if count>limit:raise ValueError('Source grew beyond media limit')
                first.update(data)
                view=memoryview(data)
                while view:view=view[os.write(output,view):]
            os.fsync(output)
        finally:os.close(output)
        if count!=before.st_size or identity(os.fstat(descriptor))!=identity(before) or identity(path.lstat())!=identity(before):
            raise ValueError('Original media changed while snapshotting')
        canonical_file(path)
        os.lseek(descriptor,0,os.SEEK_SET);second=hashlib.sha256();verified_count=0
        while True:
            data=os.read(descriptor,1024**2)
            if not data:break
            verified_count+=len(data)
            if verified_count>before.st_size:raise ValueError('Source grew during byte verification')
            second.update(data)
        if (first.digest()!=second.digest() or identity(os.fstat(descriptor))!=identity(before)
                or identity(path.lstat())!=identity(before)):
            raise ValueError('Source bytes or identity changed during verification')
        canonical_file(path)
        return dict(file=str(destination),width=source['width'],height=source['height'],sha256=first.hexdigest(),original_identity=identity(before))
    except Exception:
        if created:destination.unlink(missing_ok=True)
        raise
    finally:os.close(descriptor)


def stream(command,timeout,max_bytes,stderr_path=None):
    """Bound child output and deadline even if the codec stops producing bytes."""
    log=open(stderr_path,'xb') if stderr_path else subprocess.DEVNULL
    child=subprocess.Popen(command,stdout=subprocess.PIPE,stderr=log)
    events=queue.Queue(maxsize=4);stop=threading.Event();deadline=time.monotonic()+timeout
    def reader():
        try:
            while not stop.is_set():
                data=child.stdout.read(65536)
                while not stop.is_set():
                    try:events.put(data,timeout=.1);break
                    except queue.Full:pass
                if not data:break
        except OSError:pass
    thread=threading.Thread(target=reader,daemon=True);thread.start();total=0
    try:
        while True:
            if time.monotonic()>deadline:raise TimeoutError('Media codec exceeded bounded deadline')
            try:data=events.get(timeout=.2)
            except queue.Empty:continue
            if not data:break
            total+=len(data)
            if total>max_bytes:raise ValueError('Media codec output exceeds its bounded inventory')
            yield data
        status=child.wait(timeout=max(.1,deadline-time.monotonic()))
        if status:raise ValueError('Media codec refused this original input')
    finally:
        stop.set()
        if child.poll() is None:child.kill()
        child.wait(timeout=5);child.stdout.close()
        if stderr_path:log.close()


def capture(command,timeout=60,max_bytes=64*1024**2):
    return b''.join(stream(command,timeout,max_bytes))


def probe(ffprobe,path,with_frames=False):
    command=[str(ffprobe),'-v','error','-max_alloc',str(256*1024**2),'-select_streams','v:0','-show_streams']
    if with_frames:command+=['-show_frames']
    command+=['-show_entries','stream=width,height,time_base,codec_name,r_frame_rate,nb_frames:stream_tags=rotate:stream_side_data=rotation:frame=best_effort_timestamp','-of','json',str(path)]
    data=json.loads(capture(command,timeout=120))
    streams=data.get('streams',[])
    if len(streams)!=1:raise ValueError('Exactly one selected visual stream is required')
    value=streams[0]
    width,height=value.get('width'),value.get('height')
    if type(width)!=int or type(height)!=int or not 0<width<=4096 or not 0<height<=4096 or width*height>8*1024**2:
        raise ValueError('Original media exceeds the pilot4096dimension/8Mpixel envelope')
    rotation=[value.get('tags',{}).get('rotate',0)]+[x.get('rotation',0) for x in value.get('side_data_list',[])]
    if any(Fraction(str(x))%360!=0 for x in rotation):raise ValueError('Rotated original media requires explicit GPU orientation support')
    if with_frames:
        frames=data.get('frames',[])
        if not 2<=len(frames)<=MAX_FRAMES:raise ValueError('Unsupported bounded source frame inventory')
        base=Fraction(value['time_base'])
        if base<=0:raise ValueError('Invalid source time base')
        timestamps=[]
        for frame in frames:
            stamp=frame.get('best_effort_timestamp')
            if type(stamp)!=int:raise ValueError('Every original frame requires an exact presentation timestamp')
            timestamps.append(stamp*base)
        if any(a>=b for a,b in zip(timestamps,timestamps[1:])):
            raise ValueError('Original video timestamps must be strictly increasing')
        return value,timestamps
    return value


def fraction_text(value):
    return f'{value.numerator}/{value.denominator}'


def select_pts(timestamps,start,end,count=25,fps=24):
    """Nearest original PTS at physical24fps; earlier frame wins exact ties."""
    if not (type(start)==int and type(end)==int and 0<=start<end<len(timestamps) and end-start<4096 and count==25 and fps==24):
        raise ValueError('Invalid original source-frame window')
    window=timestamps[start:end+1]
    if any(not isinstance(t,Fraction) for t in window) or any(a>=b for a,b in zip(window,window[1:])):
        raise ValueError('Source PTS must be increasing exact fractions')
    targets=[window[0]+Fraction(i,fps) for i in range(count)]
    if targets[-1]>window[-1]:raise ValueError('Source window does not support25frames at physical24fps; choose a longer window')
    gaps=sorted(b-a for a,b in zip(window,window[1:]));median=gaps[len(gaps)//2]
    max_gap=min(Fraction(1,6),max(Fraction(1,12),3*median))
    if any(gap>max_gap for gap in gaps):raise ValueError('Source window contains unsupported timestamp gaps')
    frames=[]
    for ordinal,target in enumerate(targets):
        j=bisect.bisect_left(window,target)
        candidates=[k for k in (j-1,j) if 0<=k<len(window)]
        chosen=min(candidates,key=lambda k:(abs(window[k]-target),k))
        error=window[chosen]-target
        if abs(error)>Fraction(1,12):raise ValueError('Nearest source frame is too far from its physical target timestamp')
        frames.append(dict(output_index=ordinal,source_frame=start+chosen,source_pts=fraction_text(window[chosen]),target_pts=fraction_text(target),pts_error=fraction_text(error),raw_file=f'frames/frame-{ordinal:05d}.rgb'))
    chosen={x['source_frame'] for x in frames}
    return dict(frames=frames,fps=fps,source_start_frame=start,source_end_frame=end,
                time_policy='Exact Fraction nearest original PTS; earlier frame wins ties; no speed reinterpretation',
                median_source_interval=fraction_text(median),max_allowed_source_gap=fraction_text(max_gap),
                duplicate_output_indices=[i for i in range(1,count) if frames[i]['source_frame']==frames[i-1]['source_frame']],
                dropped_source_indices=[i for i in range(start,end+1) if i not in chosen],
                maximum_absolute_pts_error=fraction_text(max(abs(Fraction(x['pts_error'])) for x in frames)))


def decode_selected(ffmpeg,motion,selection,job):
    job=Path(job);(job/'frames').mkdir(mode=0o700)
    first={}
    for frame in selection['frames']:first.setdefault(frame['source_frame'],frame['raw_file'])
    unique=sorted(first);frame_bytes=motion['width']*motion['height']*3
    expression='+'.join(f'eq(n\\,{i})' for i in unique)
    command=[str(ffmpeg),'-v','error','-max_alloc',str(256*1024**2),'-noautorotate','-i',motion['file'],'-map','0:v:0','-an','-sn','-dn',
             '-vf','select='+expression,'-fps_mode','passthrough','-pix_fmt','rgb24','-f','rawvideo','pipe:1']
    pending=bytearray();index=0
    for chunk in stream(command,180,frame_bytes*len(unique),job/'media-decode.log'):
        pending.extend(chunk)
        while len(pending)>=frame_bytes:
            if index>=len(unique):raise ValueError('Codec returned unexpected extra frames')
            path=job/first[unique[index]]
            with path.open('xb') as handle:handle.write(memoryview(pending)[:frame_bytes])
            del pending[:frame_bytes];index+=1
    if pending or index!=len(unique):raise ValueError('Codec returned incomplete selected source frames')
    for frame in selection['frames']:
        if first[frame['source_frame']]!=frame['raw_file']:
            # Byte storage copy only: duplicate original selection, no pixel work.
            with (job/first[frame['source_frame']]).open('rb') as source,(job/frame['raw_file']).open('xb') as destination:
                shutil.copyfileobj(source,destination,1024**2)


def prepare_media(request,job,ffmpeg):
    job=Path(job);ffprobe=Path(ffmpeg).with_name('ffprobe')
    (job/'snapshots').mkdir(mode=0o700)
    reference=snapshot(request['reference'],job/'snapshots'/('reference'+Path(request['reference']['path']).suffix.lower()))
    if request['reference_pose_mode']=='manual_imported' and request['reference_pose']['reference_image_sha256']!=reference['sha256']:
        raise ValueError('Imported BODY18 image fingerprint does not match the original Character Image snapshot')
    motion=snapshot(request['motion_source'],job/'snapshots'/('motion'+Path(request['motion_source']['path']).suffix.lower()))
    ref_meta=probe(ffprobe,reference['file'])
    if ref_meta.get('codec_name') not in ('png','mjpeg'):raise ValueError('Pilot reference input must be original PNG or JPEG')
    movie_meta,pts=probe(ffprobe,motion['file'],True)
    for declared,actual in [(reference,ref_meta),(motion,movie_meta)]:
        if (declared['width'],declared['height'])!=(actual['width'],actual['height']):
            raise ValueError('Original source dimensions differ from authored asset metadata')
    selection=select_pts(pts,request['motion']['start_frame'],request['motion']['end_frame'])
    decode_selected(ffmpeg,motion,selection,job)
    result=dict(reference=reference,motion=motion,**selection,ffmpeg=str(ffmpeg),raw_format='RGB24 tightpacked original source dimensions; noCPU spatial operations')
    (job/'media.json').write_text(json.dumps(result,indent=2)+'\n')
    return result
