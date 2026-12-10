"""Original native 3D demo through real validated bridge commands; no downloaded assets."""
import argparse,json,pathlib,subprocess
p=argparse.ArgumentParser();p.add_argument('--bridge',required=True);p.add_argument('--output',required=True);a=p.parse_args()
child=subprocess.Popen([str(pathlib.Path(a.bridge).resolve())],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def call(op,**fields):
    child.stdin.write(json.dumps(dict(version=1,id=1,op=op,**fields))+'\n');child.stdin.flush()
    reply=json.loads(child.stdout.readline())
    if not reply.get('ok'): raise RuntimeError(reply)
    return reply['result']
def apply(commands):
    call('apply',expectedRevision=call('query')['revision'],commands=commands)
d=json.loads((pathlib.Path(__file__).parent/'two-solids.json').read_text())
c=d['compositions'][0];c.update(name='Native primitive scene',width=640,height=360,duration={'num':4,'den':1})
c['layers']=c['layers'][:1];c['layerOrder']=[c['layers'][0]['id']]
c['layers'][0].update(size=[640,360],colorLinear=[0.018,0.024,0.045,1])
apply([dict(op='replaceDocument',document=d)])
ids=[]
for kind in ['cube','sphere','cylinder']:
    apply([dict(op='addPrimitive',kind=kind)])
    ids.append(call('query')['document']['compositions'][0]['layerOrder'][-1])
d=call('query')['document']
for index,(id,color) in enumerate(zip(ids,[[.9,.18,.06],[.08,.5,.8],[.4,.15,.8]])):
    l=next(l for l in d['compositions'][0]['layers'] if l['id']==id)
    l['objectTransform']['position']=[140+index*180,180,0]
    l['size']=[220,220]
    d['extensions']['org.aetherflow.surface-lighting']['materials'][id]['color']=color
apply([dict(op='replaceDocument',document=d)])
call('save',expectedRevision=call('query')['revision'],path=str(pathlib.Path(a.output).resolve()))
child.stdin.close();assert child.wait(timeout=10)==0
print(a.output)
