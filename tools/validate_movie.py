"""macOS codec checks. Requires built afs + afs-movie and system codec access."""
from pathlib import Path
import json,subprocess,struct,zlib,uuid
from verify_png import decode,EXPECTED
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'out/prototype'/('movie-validation-'+uuid.uuid4().hex[:8]);OUT.mkdir()
def run(*args):return subprocess.run([str(x) for x in args],cwd=ROOT,check=True,capture_output=True,text=True)
seq=OUT/'oracle-sequence'
run(ROOT/'target/release/afs','sequence',ROOT/'examples/two-solids.json','--frames','0:23','--output',seq)
for n,expected in EXPECTED.items():assert decode(seq/f'frame-{n:06}.png')['rows']==[expected,expected]
# Independently construct constant 50%-alpha white PNGs with sRGB declaration.
def chunk(k,b):return struct.pack('>I',len(b))+k+b+struct.pack('>I',zlib.crc32(k+b)&0xffffffff)
top=bytes([255,0,0,128])*32+bytes([255,255,255,128])*32
bottom=bytes([0,0,255,255])*32+bytes([0,0,0,0])*32
png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',64,64,8,6,0,0,0))+chunk(b'sRGB',b'\x01')+chunk(b'IDAT',zlib.compress((b'\0'+top)*32+(b'\0'+bottom)*32))+chunk(b'IEND',b'')
alpha=OUT/'alpha-sequence';alpha.mkdir()
for n in range(3):(alpha/f'frame-{n:06}.png').write_bytes(png)
manifest=dict(status='complete',firstFrame=0,lastFrame=2,completedFrames=3,width=64,height=64,fps=dict(num=30000,den=1001))
(alpha/'manifest.json').write_text(json.dumps(manifest))
movie=OUT/'alpha.mp4';inspection=OUT/'inspection.json'
encoded=json.loads(run(ROOT/'target/release/afs-movie','encode',alpha,movie).stdout)
run(ROOT/'target/release/afs-movie','inspect',movie,inspection)
m=json.loads(inspection.read_text());assert m['frames']==3
for i,t in enumerate(m['times']):assert abs(t-i*1001/30000)<1e-6
assert abs(m['durationSeconds']-3*1001/30000)<1e-6
pixels=inspection.with_suffix('.json.rgba').read_bytes();center=list(pixels[(16*64+48)*4:(16*64+48)*4+4])
# sRGB encoding of 128/255 linear white is about 188, not encoded-space blend 128.
expected=188 if encoded['transfer']=='IEC_sRGB' else 180
assert max(abs(x-expected) for x in center[:3])<=5,center
orientation=[]
for x,y,want in [(16,16,[expected,0,0]),(48,16,[expected]*3),(16,48,[0,0,255]),(48,48,[0,0,0])]:
 got=list(pixels[(y*64+x)*4:(y*64+x)*4+3]);assert max(abs(a-b) for a,b in zip(want,got))<=8,(x,y,want,got);orientation.append(dict(x=x,y=y,expected=want,actual=got))
before=movie.read_bytes();failure=subprocess.run([str(ROOT/'target/release/afs-movie'),'encode',str(alpha),str(movie)],capture_output=True)
assert failure.returncode!=0 and movie.read_bytes()==before
# Exercise the render-queue audio mux path for every codec as well.
import wave,math,copy
wav=OUT/'tone.wav'
with wave.open(str(wav),'wb') as f:
 f.setnchannels(1);f.setsampwidth(2);f.setframerate(48000)
 f.writeframes(b''.join(struct.pack('<h',int(12000*math.sin(2*math.pi*440*i/48000))) for i in range(48000)))
source=json.loads((ROOT/'examples/editor-demo.json').read_text())
source['assets']=[dict(id='tone',type='audio',name='Tone',path=str(wav),size=[1,1],colorLinear=[0,0,0,0],duration=1)]
layer=copy.deepcopy(source['compositions'][0]['layers'][0]);layer.update(id='tone-layer',source='tone',tracks=[],opacity=1)
source['compositions'][0]['layers']=[layer];source['compositions'][0]['layerOrder']=['tone-layer']
(alpha/'Source.aetherflow.json').write_text(json.dumps(source))
codec_checks=[]
for codec,extension,fourcc in [('h264','mp4','avc1'),('prores422','mov','apcn'),('prores4444','mov','ap4h')]:
 target=OUT/f'{codec}.{extension}';info=OUT/f'{codec}.json'
 run(ROOT/'target/release/afs-movie','encode',alpha,target,codec)
 run(ROOT/'target/release/afs-movie','inspect',target,info)
 decoded=json.loads(info.read_text());assert decoded['codec']==fourcc,decoded
 assert decoded['frames']==3 and abs(decoded['durationSeconds']-3*1001/30000)<1e-6,decoded
 probe=json.loads(run(ROOT/'target/release/afs-movie','probe',target).stdout);assert probe['video'] and probe['audio']
 audio_info=OUT/f'{codec}-audio.json';run(ROOT/'target/release/afs-movie','inspect-audio',target,audio_info)
 audio=json.loads(audio_info.read_text());assert audio['rms']>0.05,audio
 frame=OUT/f'{codec}-import.png';run(ROOT/'target/release/afs-movie','frame',target,'0','1',frame);assert frame.is_file()
 rgba=info.with_suffix('.json.rgba').read_bytes()
 center=list(rgba[(16*64+48)*4:(16*64+48)*4+4]);empty=list(rgba[(48*64+48)*4:(48*64+48)*4+4])
 if codec=='prores4444':
  assert abs(center[3]-128)<=3 and empty[3]<=3,(center,empty)
 else:assert center[3]==255 and empty[3]==255
 codec_checks.append(dict(codec=codec,container=extension,fourcc=decoded['codec'],center=center,transparent_area=empty,import_frame='pass',timing='pass',audio='decoded non-silent mix'))
report=dict(status='pass',codecs=codec_checks,directory=str(OUT),independent_png_sequence='4 hand-authored pixel tables match',alpha_over_black_expected=expected,transfer=encoded["transfer"],decoded_center=center,orientation=orientation,rational_fps=m,existing_movie_refusal='pass',scope='Lossy MP4 preview; 5-byte white / 8-byte color tolerance on uniform interiors, not PNG equivalence')
(ROOT/'out/prototype/movie-validation.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
