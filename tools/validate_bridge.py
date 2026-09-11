"""Protocol, transaction and Python integration checks; standard library only."""
from pathlib import Path
import copy,json,subprocess,time,sys,statistics
from verify_png import verify
ROOT=Path(__file__).resolve().parents[1];OUT=ROOT/'out/prototype';OUT.mkdir(exist_ok=True)
p=subprocess.Popen([str(ROOT/'target/release/afs-bridge')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
seq=0
def call(op,ok=True,**kw):
 global seq
 seq+=1;p.stdin.write(json.dumps(dict(version=1,id=seq,op=op,**kw))+'\n');p.stdin.flush();v=json.loads(p.stdout.readline());assert v['id']==seq;assert v['ok']==ok,v
 return v.get('result',v.get('error'))
initial=call('query');fixture=json.loads((ROOT/'examples/two-solids.json').read_text())
call('prepare',expectedRevision=0,commands=[dict(op='replaceDocument',document=fixture)])
assert call('query')['revision']==0
call('cancel');call('commit',ok=False);assert call('query')==initial
call('prepare',expectedRevision=0,commands=[dict(op='replaceDocument',document=fixture)])
assert call('commit')['revision']==1;assert call('query')['document']==fixture
call('undo',expectedRevision=1);assert call('query')['document']==initial['document']
call('redo',expectedRevision=2);assert call('query')['document']==fixture
call('apply',ok=False,expectedRevision=3,commands=[dict(op='position',layer='solid-red',value=[8,0]),dict(op='opacity',layer='solid-blue',value=2)])
assert call('query')['revision']==3 and call('query')['document']==fixture
assert call('apply',ok=False,expectedRevision=0,commands=[])['code']=='REVISION_CONFLICT'
call('save',expectedRevision=3,path=str(OUT/'protocol.aetherflow.json'));assert not call('query')['dirty']
saved_path=OUT/'protocol.aetherflow.json';original=saved_path.read_bytes();saved_path.write_text('{"external":true}')
assert call('save',ok=False,expectedRevision=3,path=str(saved_path))['code']=='EXTERNAL_CHANGE'
assert saved_path.read_text()=='{"external":true}'
saved_path.write_bytes(original)
frames=OUT/'protocol-frames';frames.mkdir(exist_ok=True)
for f in [0,6,12,23]:call('render',frame=f,path=str(frames/f'frame-{f:04}.png'))
comparison=verify(frames)
# Full input line is the commit boundary; disconnect with a partial request cannot save.
partial_path=OUT/'must-not-exist.json'
p2=subprocess.Popen([str(ROOT/'target/release/afs-bridge')],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
p2.communicate(json.dumps(dict(version=1,id=1,op='save',expectedRevision=0,path=str(partial_path))).encode(),timeout=5)
assert not partial_path.exists() and p2.returncode==0
# Same operators, 100 layers and exactly 1,000 position keys.
stress=copy.deepcopy(initial['document']);c=stress['compositions'][0];template=c['layers'][1];c['layers']=[];c['layerOrder']=[]
for n in range(100):
 l=copy.deepcopy(template);l.update(id=f'layer-{n}',name=f'Layer {n+1}',size=[30,20],position=[n%10*60,n//10*30]);l['tracks']=[dict(property='position',interpolation='linear',keys=[dict(time=dict(num=k,den=3),value=[n%10*60+k,n//10*30]) for k in range(10)])];c['layers'].append(l);c['layerOrder'].append(l['id'])
(ROOT/'examples/interaction-stress.json').write_text(json.dumps(stress,indent=2)+'\n')
t0=time.perf_counter();call('apply',expectedRevision=3,commands=[dict(op='replaceDocument',document=stress)]);batch_ms=(time.perf_counter()-t0)*1000
samples=[]
for _ in range(30):
 t0=time.perf_counter();call('query');samples.append((time.perf_counter()-t0)*1000)
p.stdin.close();assert p.wait(timeout=5)==0
r=subprocess.run([sys.executable,'examples/build_animation.py','--bridge','target/release/afs-bridge','--output','out/prototype/python-demo'],cwd=ROOT,capture_output=True,text=True);assert r.returncode==0,r.stderr
(OUT/'bridge-report.json').write_text(json.dumps(dict(status='pass',atomic_undo=True,malformed_batch_rollback=True,cancellation=True,partial_disconnect_no_save=True,revision_conflict=True,independent_png=comparison,stress_layers=100,stress_keys=1000,thousand_key_batch_ms=batch_ms,query_samples_ms=samples,query_median_ms=statistics.median(samples),python=sys.version,python_example_stdout=r.stdout,runtime_policy='Optional user-selected Python 3; no packages installed; core app does not spawn or require Python'),indent=2)+'\n')
print('Protocol, independent PNG, 1000-key batch, and Python example: pass')
