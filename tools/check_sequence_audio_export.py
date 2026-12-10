"""Synthetic native encode test: known tone levels after two source trims."""
from pathlib import Path
import json, math, shutil, struct, subprocess, tempfile, wave
root=Path(__file__).resolve().parents[1]
helper=root/'target/release/afs-movie'
def run(*args): subprocess.run([str(helper),*map(str,args)],check=True,stdout=subprocess.PIPE)
def t(n): return dict(num=n,den=1)
results=[]
with tempfile.TemporaryDirectory(prefix='afs-audio-export-') as temp:
    folder=Path(temp);wav=folder/'tone.wav'
    with wave.open(str(wav),'wb') as f:
        f.setparams((1,2,48000,0,'NONE','not compressed'))
        f.writeframes(b''.join(struct.pack('<h',round(32767*[.8,.2,.4][i//48000]*math.sin(2*math.pi*440*i/48000))) for i in range(144000)))
    layers=[dict(id=f'segment-{i}',source='tone',visible=True,opacity=1,timing=dict(start=t(-1),inPoint=t(i),outPoint=t(i+1))) for i in range(2)]
    doc=dict(activeComposition='output',assets=[dict(id='tone',type='audio',path=str(wav),duration=3)],compositions=[dict(id='output',duration=t(2),layers=[dict(id='route',source='sequence',visible=True,opacity=1),dict(id='unused',source='tone',visible=True,opacity=1)]),dict(id='sequence',duration=t(2),layers=layers)],extensions={'org.aetherflow.audio-routing.v1':{'output':['route']}})
    (folder/'Source.aetherflow.json').write_text(json.dumps(doc))
    (folder/'manifest.json').write_text(json.dumps(dict(status='complete',firstFrame=0,lastFrame=1,completedFrames=2,width=640,height=360,fps=t(1))))
    png=root/'out/prototype/picture-sequence/Body_and_End_Cards-01-Delivery_node-2-47.png'
    for i in range(2): shutil.copyfile(png,folder/f'frame-{i:06}.png')
    for codec,ext in [('h264','mp4'),('prores4444','mov')]:
        output=folder/f'{codec}.{ext}';report=folder/f'{codec}.json'
        run('encode',folder,output,codec);run('inspect-audio',output,report)
        data=json.loads(report.read_text());expected=math.sqrt((.2**2+.4**2)/4)
        assert abs(data['rms']-expected)<.012,(codec,data,expected)
        assert 94000<=data['samples']<=99000,(codec,data)
        results.append(dict(codec=codec,expected_rms=expected,tolerance=.012,**data))
print(json.dumps(dict(status='pass',results=results),indent=2))
