"""Owned media fixtures, native audio mixing and portable source export checks."""
from pathlib import Path
import json, subprocess, uuid, hashlib
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'out/prototype'/('media-validation-'+uuid.uuid4().hex[:8]);OUT.mkdir()
AFS=ROOT/'target/release/afs'; MOVIE=ROOT/'target/release/afs-movie'
def run(*args):
 return subprocess.run([str(x) for x in args],cwd=ROOT,check=True,capture_output=True,text=True)
def probe(p):return json.loads(run(MOVIE,'probe',p).stdout)
video=probe(ROOT/'examples/media/Motion.mp4');audio=probe(ROOT/'examples/media/Soft Chord.wav')
assert video['video'] and audio['audio'] and not audio['video']
run(MOVIE,'frame',ROOT/'examples/media/Motion.mp4',0,24,OUT/'video-0.png')
run(MOVIE,'frame',ROOT/'examples/media/Motion.mp4',24,24,OUT/'video-24.png')
assert (OUT/'video-0.png').read_bytes() != (OUT/'video-24.png').read_bytes()
base=json.loads((ROOT/'examples/media-playground.json').read_text())
for item in base['assets']:item['path']=str(ROOT/'examples'/item['path'])
c=base['compositions'][0];base['compositions']=[c];c['width']=64;c['height']=64;c['fps']={'num':30000,'den':1001}
c['layers']=[c['layers'][0],c['layers'][-1]];c['layers'][0]['size']=[64,64];c['layerOrder']=[x['id'] for x in c['layers']]
base['assets']=[x for x in base['assets'] if x['type']=='audio']
reports=[]
for gain in [1.,0.25,0.]:
 c['layers'][-1]['opacity']=gain
 project=OUT/f'gain-{gain}.json';project.write_text(json.dumps(base))
 seq=OUT/f'sequence-{gain}';run(AFS,'sequence',project,'--frames','15:44','--output',seq)
 assert not Path(json.loads((seq/'Source.aetherflow.json').read_text())['assets'][0]['path']).is_absolute()
 movie=OUT/f'gain-{gain}.mp4';encoded=json.loads(run(MOVIE,'encode',seq,movie).stdout)
 inspect=OUT/f'video-{gain}.json';run(MOVIE,'inspect',movie,inspect);m=json.loads(inspect.read_text())
 assert m['frames']==30,m
 assert abs(m['durationSeconds']-30*1001/30000)<0.002,m
 for i,t in enumerate(m['times']):assert abs(t-i*1001/30000)<1e-5,(i,t)
 inspection=OUT/f'audio-{gain}.json';run(MOVIE,'inspect-audio',movie,inspection);a=json.loads(inspection.read_text())
 reports.append(dict(gain=gain,video=m,audio=a,encoding=encoded))
rms=[x['audio']['rms'] for x in reports]
assert rms[0]>0.01 and abs(rms[1]/rms[0]-.25)<.03 and rms[2]<.0001,rms
result=dict(status='pass',directory=str(OUT),source_probe=dict(video=video,audio=audio),frame_decode='different frames at 0 and 1 second',mixed_export=reports,scope='Native decode and gain-controlled PCM measurement; NTSC range export preserves video timing. Device audibility and long-run sync are not inferred from these checks.')
(ROOT/'out/prototype/media-validation.json').write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result,indent=2))
