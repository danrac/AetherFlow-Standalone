"""Optional Python 3, standard library only. No packages or system changes.
Run: python3 examples/build_animation.py --bridge target/release/afs-bridge --output out/python-demo
The bridge is a private child process; no network port or automatic script loading.
"""
import argparse, json, pathlib, subprocess
p=argparse.ArgumentParser();p.add_argument('--bridge',required=True);p.add_argument('--output',required=True);a=p.parse_args()
out=pathlib.Path(a.output).resolve();out.mkdir(parents=True,exist_ok=True)
process=subprocess.Popen([str(pathlib.Path(a.bridge).resolve())],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
sequence=0
def call(op,**fields):
 global sequence
 sequence+=1
 process.stdin.write(json.dumps(dict(version=1,id=sequence,op=op,**fields))+'\n');process.stdin.flush()
 reply=json.loads(process.stdout.readline())
 if not reply.get('ok'): raise RuntimeError(reply)
 return reply['result']
# Build a complete composition locally, then submit one atomic transaction.
def solid(id,name,color,size,position,tracks):
 return dict(id=id,type='solid',name=name,size=size,colorLinear=color,position=position,opacity=1,visible=True,blend='normal',tracks=tracks)
def key(seconds,value):return dict(time=dict(num=seconds,den=1),value=value)
document=dict(format='aetherflow.project',schemaVersion=1,requiredFeatures=['composition.v1','solid.v1','linear-tracks.v1','normal-over.v1'],documentId='python-document',assets=[],extensions={},compositions=[dict(id='python-composition',name='Built with Python',width=640,height=360,fps=dict(num=24,den=1),duration=dict(num=4,den=1),workingSpace='linear-srgb',coverage='pixel-center-point-v1',layerOrder=['background','moving'],layers=[solid('background','Background',[.015,.025,.065,1],[640,360],[0,0],[]),solid('moving','Animated coral',[.9,.22,.08,1],[160,120],[40,120],[dict(property='position',interpolation='linear',keys=[key(0,[40,120]),key(3,[430,80])]),dict(property='opacity',interpolation='linear',keys=[key(0,.3),key(1,1)])])])])
revision=call('query')['revision']
call('prepare',expectedRevision=revision,commands=[dict(op='replaceDocument',document=document)])
revision=call('commit')['revision']
assert call('query')['document']==document
call('save',expectedRevision=revision,path=str(out/'Python Animation.aetherflow.json'))
for frame in [0,24,48,72,95]:call('render',frame=frame,path=str(out/f'frame-{frame:04}.png'))
process.stdin.close();assert process.wait(timeout=10)==0
print(out/'Python Animation.aetherflow.json')
