"""New authoring commands through the real stdio bridge, and old-reader refusal."""
from pathlib import Path
import json,subprocess,zipfile,hashlib
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/prototype';n=0
p=subprocess.Popen([str(ROOT/'target/release/afs-bridge')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def call(op,**kw):
 global n
 n+=1;p.stdin.write(json.dumps(dict(version=1,id=n,op=op,**kw))+'\n');p.stdin.flush();return json.loads(p.stdout.readline())
def good(op,**kw):
 r=call(op,**kw);assert r['ok'],r;return r['result']
d=good('query')['document'];c=d['compositions'][0]
good('apply',expectedRevision=0,commands=[dict(op='compositionSettings',name='Script authoring',width=640,height=360,fps=dict(num=30000,den=1001),duration=dict(num=4,den=1))])
copy=json.loads(json.dumps(c['layers'][1]));copy['id']='script-copy';copy['name']='Script copy'
order=c['layerOrder']+['script-copy']
good('apply',expectedRevision=1,commands=[dict(op='addSolid',value=copy),dict(op='layerOrder',value=order)])
r=call('apply',expectedRevision=2,commands=[dict(op='layerOrder',value=['missing'])]);assert not r['ok'];assert good('query')['revision']==2
d=good('query')['document'];d['requiredFeatures'].append('eased-tracks.v1')
for t in d['compositions'][0]['layers'][1]['tracks']:t['interpolation']='smooth'
good('apply',expectedRevision=2,commands=[dict(op='replaceDocument',document=d)])
project=OUT/'script-authoring.aetherflow.json';good('save',expectedRevision=3,path=str(project))
good('undo',expectedRevision=3);assert 'eased-tracks.v1' not in good('query')['document']['requiredFeatures']
p.stdin.close();p.wait(timeout=5);assert p.returncode==0
# A prior shipped reader must reject new semantics instead of opening a degraded scene.
archive=ROOT.parent/'AetherFlow-Studio-Prototype-0.4-mac-arm64.zip'
prior=dict(version='0.4',result='not run: preserved 0.4 archive unavailable')
if archive.exists():
 with zipfile.ZipFile(archive) as z:old=z.read('AetherFlow Prototype/AetherFlow Studio.app/Contents/MacOS/afs-bridge')
 compat=OUT/'compatibility';compat.mkdir(exist_ok=True);binary=compat/'afs-bridge-0.4';binary.write_bytes(old);binary.chmod(0o755)
 r=subprocess.run([str(binary),str(project)],input=b'',capture_output=True)
 assert r.returncode!=0 and b'UNSUPPORTED_FEATURE' in r.stderr,(r.returncode,r.stderr)
 prior=dict(version='0.4',sha256=hashlib.sha256(old).hexdigest(),result='refuses eased-tracks.v1')
report=dict(status='pass',commands=['compositionSettings','addSolid + layerOrder atomic batch','invalid ordering rollback','eased document replacement + undo'],prior_reader=prior)
(OUT/'authoring-protocol.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
