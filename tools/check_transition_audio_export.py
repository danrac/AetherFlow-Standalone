"""Twelve-second native encode/decode fixture with a two-second crossfade."""
from pathlib import Path
import json,math,shutil,struct,subprocess,tempfile,wave
root=Path(__file__).resolve().parents[1];helper=root/'target/release/afs-movie'
def t(n):return dict(num=n,den=1)
with tempfile.TemporaryDirectory(prefix='afs-transition-') as temp:
 p=Path(temp);wav=p/'tone.wav'
 with wave.open(str(wav),'wb') as f:
  f.setparams((1,2,48000,0,'NONE','none'));f.writeframes(b''.join(struct.pack('<h',round(32767*.2*math.sin(2*math.pi*440*i/48000))) for i in range(7*48000)))
 a=dict(id='a',source='tone',visible=True,opacity=1,timing=dict(start=t(0),inPoint=t(0),outPoint=t(7)))
 b=dict(id='b',source='tone',visible=True,opacity=1,timing=dict(start=t(5),inPoint=t(5),outPoint=t(12)),tracks=[dict(property='opacity',interpolation='linear',keys=[dict(time=t(5),value=0),dict(time=t(7),value=1)])])
 doc=dict(activeComposition='c',compositions=[dict(id='c',duration=t(12),layers=[a,b])],assets=[dict(id='tone',type='audio',path=str(wav),duration=7)],extensions={'org.aetherflow.audio-fades.v1':{'a':[5,7]}})
 (p/'Source.aetherflow.json').write_text(json.dumps(doc));(p/'manifest.json').write_text(json.dumps(dict(status='complete',firstFrame=0,lastFrame=11,completedFrames=12,width=640,height=360,fps=t(1))))
 png=root/'out/prototype/picture-sequence/Body_and_End_Cards-01-Delivery_node-2-47.png'
 for i in range(12):shutil.copyfile(png,p/f'frame-{i:06}.png')
 results=[]
 for codec,ext in [('h264','mp4'),('prores4444','mov')]:
  out=p/f'{codec}.{ext}';report=p/f'{codec}.json'
  subprocess.run([str(helper),'encode',str(p),str(out),codec],check=True,capture_output=True)
  subprocess.run([str(helper),'inspect-audio',str(out),str(report)],check=True,capture_output=True)
  data=json.loads(report.read_text());probe=json.loads(subprocess.check_output([str(helper),'probe',str(out)]))
  assert abs(data['rms']-.2/math.sqrt(2))<.005,data
  assert data['peak']<.22,data
  assert abs(data['samples']-576000)<2048,data
  assert abs(probe['duration']-12)<.05,probe
  results.append(dict(codec=codec,**data,duration=probe['duration']))
 print(json.dumps(dict(status='pass',expected_rms=.2/math.sqrt(2),rms_tolerance=.005,peak_limit=.22,results=results),indent=2))
