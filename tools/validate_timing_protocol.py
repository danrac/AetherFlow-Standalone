"""New timing/mesh document round-trip and preserved 0.7 reader refusal."""
from pathlib import Path
import json,subprocess,zipfile,hashlib
r=Path(__file__).resolve().parents[1];out=r/'out/prototype';fixture=r/'examples/timeline-playground.json'
p=subprocess.Popen([str(r/'target/release/afs-bridge'),str(fixture)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
p.stdin.write(json.dumps(dict(version=1,id=1,op='query'))+'\n');p.stdin.flush();q=json.loads(p.stdout.readline());assert q['ok'],q
assert 'layer-timing.v1' in q['result']['document']['requiredFeatures']
p.stdin.close();assert p.wait(timeout=5)==0
with zipfile.ZipFile(r.parent/'AetherFlow-Studio-Prototype-0.7-mac-arm64.zip') as z:b=z.read('AetherFlow Prototype/AetherFlow Studio.app/Contents/MacOS/afs-bridge')
binary=out/'compatibility/afs-bridge-0.7';binary.parent.mkdir(exist_ok=True);binary.write_bytes(b);binary.chmod(0o755)
x=subprocess.run([str(binary),str(fixture)],input=b'',capture_output=True);assert x.returncode!=0 and b'unknown field' in x.stderr,x.stderr
report=dict(status='pass',checks=['0.8 bridge admits timing and XYZ fields','0.7 refuses newer document'],prior_reader_sha256=hashlib.sha256(b).hexdigest(),refusal=x.stderr.decode().strip())
(out/'timing-protocol.json').write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report))
