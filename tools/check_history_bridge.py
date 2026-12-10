"""Exercise real bridge stdin/stdout; no user project or filesystem mutation."""
from pathlib import Path
import json, subprocess
root=Path(__file__).resolve().parents[1]
p=subprocess.Popen([str(root/'target/release/afs-bridge')],stdin=subprocess.PIPE,stdout=subprocess.PIPE,text=True)
seq=0
try:
 def send(op,**fields):
  global seq
  seq+=1
  p.stdin.write(json.dumps(dict(version=1,id=seq,op=op,**fields))+'\n');p.stdin.flush()
  result=json.loads(p.stdout.readline());assert result['id']==seq;return result
 caps=send('capabilities');assert caps['ok'] and len(caps['result']['capabilities'])==2
 doc=send('query')['result'];layer=doc['document']['compositions'][0]['layers'][0]['id']
 h=send('history')['result'];assert h['current']==0
 preview=send('prepare',expectedRevision=doc['revision'],commands=[dict(op='name',layer=layer,value='History bridge check')]);assert preview['ok'] and preview['result']['changedLayers']==[layer]
 assert send('history')['result']['current']==0
 committed=send('commit');assert committed['ok'];revision=committed['result']['revision']
 assert send('history')['result']['current']==1
 restored=send('historyGoto',expectedRevision=revision,index=0);assert restored['ok']
 stale=send('historyGoto',expectedRevision=revision,index=1);assert not stale['ok'] and stale['error']['code']=='REVISION_CONFLICT'
 result=dict(status='pass',capability_count=2,prepared_without_mutation=True,committed=True,history_restore=True,stale_refused=True,live_desktop=False)
 (root/'out/prototype/history-bridge-check.json').write_text(json.dumps(result,indent=2)+'\n')
 print(json.dumps(result))
finally:
 p.stdin.close();p.wait(timeout=10)
