"""Project composition activation and old reader refusal through real binaries."""
from pathlib import Path
import json,subprocess,zipfile,hashlib
r=Path(__file__).resolve().parents[1];out=r/'out/prototype'
p=subprocess.Popen([str(r/'target/release/afs-bridge'),str(r/'examples/media-playground.json')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
def call(op,**kw):
 p.stdin.write(json.dumps(dict(version=1,id=1,op=op,**kw))+'\n');p.stdin.flush();x=json.loads(p.stdout.readline());assert x['ok'],x;return x['result']
q=call('query');c=q['document']['compositions'][1]
call('activate',expectedRevision=q['revision'],compositionId=c['id']);q=call('query');assert q['document']['activeComposition']==c['id']
call('apply',expectedRevision=q['revision'],commands=[dict(op='property',layer=c['layers'][0]['id'],property='anchor',value=[128,128])]);q=call('query');assert q['document']['compositions'][1]['layers'][0]['transform']['anchor']==[128,128]
p.stdin.close();p.wait(timeout=5)
archive=r.parent/'AetherFlow-Studio-Prototype-0.6-mac-arm64.zip'
prior='not run: preserved archive unavailable'
if archive.exists():
 with zipfile.ZipFile(archive) as z:b=z.read('AetherFlow Prototype/AetherFlow Studio.app/Contents/MacOS/afs-bridge')
 binary=out/'compatibility/afs-bridge-0.6';binary.parent.mkdir(exist_ok=True);binary.write_bytes(b);binary.chmod(0o755)
 x=subprocess.run([str(binary),str(r/'examples/media-playground.json')],input=b'',capture_output=True)
 assert x.returncode!=0 and b'unknown field `source`' in x.stderr,x.stderr
 prior=dict(sha256=hashlib.sha256(b).hexdigest(),refusal='unknown source field before feature admission; project not opened')
report=dict(status='pass',checks=['activate composition','generic anchor property in active comp'],prior_reader=prior)
(out/'project-protocol.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
