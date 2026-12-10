"""Reproducible, self-authored synthetic plate. Python is fixture tooling, not an app dependency."""
from pathlib import Path
import math, json, struct, zlib, subprocess
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'out/tracking-keyer-demo'
OUT.mkdir(parents=True,exist_ok=True)
def chunk(kind,data):
 return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
def png(path,w,h,rgba):
 scan=b''.join(b'\0'+rgba[y*w*4:(y+1)*w*4] for y in range(h))
 path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'IDAT',zlib.compress(scan))+chunk(b'IEND',b''))
def noise(x,y):
 n=((x*374761393+y*668265263)&0xffffffffffffffff)
 n=((n^(n>>13))*1274126177)&0xffffffffffffffff
 return ((n^(n>>16))&65535)/65535
def texture(x,y):
 x,y=x/2,y/2;ix,iy=math.floor(x),math.floor(y);u,v=x-ix,y-iy
 return (noise(ix,iy)*(1-u)+noise(ix+1,iy)*u)*(1-v)+(noise(ix,iy+1)*(1-u)+noise(ix+1,iy+1)*u)*v
truth=[]
for f in range(24):
 cx,cy=64+f*.6,64+f*.35;rgba=bytearray()
 for y in range(128):
  for x in range(192):
   dx,dy=x+.5-cx,y+.5-cy
   if abs(dx)<22 and abs(dy)<22:
    t=texture(dx+64,dy+64);p=[int(100+150*t),int(10+35*t),int(20+50*t),255]
   else:p=[0,int(150+20*math.sin(x*.02+y*.03)),0,255]
   rgba.extend(p)
 png(OUT/f'frame-{f:06}.png',192,128,rgba)
 truth.append({'frame':f,'position':[cx,cy]})
(OUT/'ground-truth.json').write_text(json.dumps(truth,indent=2))
(OUT/'manifest.json').write_text(json.dumps(dict(status='complete',firstFrame=0,lastFrame=23,completedFrames=24,fps={'num':24,'den':1},width=192,height=128)))
d=json.loads((ROOT/'examples/editor-demo.json').read_text())
(OUT/'Source.aetherflow.json').write_text(json.dumps(d))
video=OUT/'plate.mov'
if not video.exists():subprocess.run([str(ROOT/'target/release/afs-movie'),'encode',str(OUT),str(video),'prores4444'],check=True)
print(video)
