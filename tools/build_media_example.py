"""Create small owned fixtures and a reusable project with every admitted source type."""
from pathlib import Path
import json,math,struct,zlib,wave,shutil
R=Path(__file__).resolve().parents[1];M=R/'examples/media';M.mkdir(exist_ok=True)
def chunk(k,b):return struct.pack('>I',len(b))+k+b+struct.pack('>I',zlib.crc32(k+b)&0xffffffff)
w,h=320,160
rows=[]
for y in range(h):
 row=bytearray([0])
 for x in range(w):
  u=x/w;v=y/h;row.extend((int(35+190*u),int(195-90*u+35*v),int(225-30*v),255))
 rows.append(bytes(row))
(M/'Gradient.png').write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,h,8,6,0,0,0))+chunk(b'sRGB',b'\x01')+chunk(b'IDAT',zlib.compress(b''.join(rows)))+chunk(b'IEND',b''))
(M/'Orbit.svg').write_text('<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256"><circle cx="128" cy="128" r="98" fill="none" stroke="#ba9cff" stroke-width="18"/><ellipse cx="128" cy="128" rx="110" ry="42" fill="none" stroke="#57e0cc" stroke-width="10" transform="rotate(-35 128 128)"/><circle cx="128" cy="128" r="35" fill="#ffb45c"/><circle cx="215" cy="65" r="18" fill="#ff78d3"/></svg>')
(M/'Cube.obj').write_text('v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\nf 1 2 3 4\nf 5 8 7 6\nf 1 5 6 2\nf 2 6 7 3\nf 3 7 8 4\nf 5 1 4 8\n')
with wave.open(str(M/'Soft Chord.wav'),'wb') as f:
 f.setparams((1,2,48000,0,'NONE','not compressed'))
 f.writeframes(b''.join(struct.pack('<h',int(2500*math.sin(math.pi*i/(48000*4))**2*sum(math.sin(2*math.pi*hz*i/48000) for hz in (220,275,330))/3)) for i in range(48000*4)))
shutil.copy2(R/'out/prototype/Color Rhythms.mp4',M/'Motion.mp4')
d=json.loads((R/'examples/editor-demo.json').read_text());d['documentId']='media-playground';d['requiredFeatures'] += ['eased-tracks.v1','project-items.v1','composition-instances.v1','transform-2d.v1','color-effects.v1','media-sources.v1']
c=d['compositions'][0];c.update(id='main',name='Media playground',width=1280,height=720);background=c['layers'][0];background.update(id='background',name='Ink',position=[0,0],size=[1280,720],colorLinear=[.012,.02,.04,1]);c['layers']=[background];c['layerOrder']=['background']
def asset(id,name,kind,size,path,duration=None):
 a=dict(id=id,name=name,type=kind,size=size,colorLinear=[1,1,1,1],path='media/'+path)
 if duration:a['duration']=duration
 return a
d['assets']=[asset('gradient','Gradient','image',[320,160],'Gradient.png'),asset('orbit','Orbit vector','vector',[256,256],'Orbit.svg'),asset('cube','Cube geometry','mesh',[512,512],'Cube.obj'),asset('motion','Color rhythms footage','video',[960,540],'Motion.mp4',4),asset('chord','Soft chord','audio',[512,512],'Soft Chord.wav',4)]
def layer(id,name,source,size,p,scale=1,anchor=(0,0),rotation=0,opacity=1):
 return dict(id=id,type='solid',name=name,size=size,colorLinear=[1,1,1,1],position=p,opacity=opacity,visible=True,blend='normal',tracks=[],source=source,transform=dict(rotation=rotation,scale=[scale,scale],anchor=list(anchor)))
logo=dict(id='logo-comp',name='Orbit precomp',width=256,height=256,fps=dict(num=24,den=1),duration=dict(num=4,den=1),workingSpace='linear-srgb',coverage='pixel-center-point-v1',layers=[layer('orbit-layer','Orbit','orbit',[256,256],[128,128],1,[128,128])],layerOrder=['orbit-layer'])
logo['layers'][0]['tracks']=[dict(property='rotation',interpolation='smooth',keys=[dict(time=dict(num=0,den=1),value=-25),dict(time=dict(num=4,den=1),value=45)])]
d['compositions'].append(logo)
for l in [layer('footage','Video instance','motion',[960,540],[65,65],.75),layer('picture','Image instance','gradient',[320,160],[65,505],1.35),layer('logo-instance','Nested composition','logo-comp',[256,256],[945,190],1,[128,128]),layer('mesh-instance','OBJ instance','cube',[512,512],[1010,510],.56,[256,256]),layer('audio-instance','Audio instance','chord',[512,512],[0,0],opacity=.5)]:c['layers'].append(l);c['layerOrder'].append(l['id'])
c['layers'][-2]['tracks']=[dict(property='rotation',interpolation='smooth',keys=[dict(time=dict(num=0,den=1),value=-10),dict(time=dict(num=4,den=1),value=15)])]
(R/'examples/media-playground.json').write_text(json.dumps(d,indent=2)+'\n')
print('Created owned media fixtures and a two-composition project')
