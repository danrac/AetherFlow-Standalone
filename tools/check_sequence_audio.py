"""Exercise the real native audio planner; no media decoding or sound playback."""
import json, subprocess, tempfile
from pathlib import Path
root=Path(__file__).resolve().parents[1]
time=lambda n: dict(num=n,den=1)
child=dict(id='child',duration=time(4),layers=[dict(visible=True,source='video',opacity=1)])
main=dict(id='main',duration=time(3),layers=[dict(id='sequence-layer',visible=True,source='child',timing=dict(start=time(-1),inPoint=time(0),outPoint=time(3)))])
doc=dict(activeComposition='main',compositions=[main,child],assets=[dict(id='video',type='video',path='/unused-test-source.mov',duration=4)])
with tempfile.TemporaryDirectory(prefix='afs-sequence-audio-') as temp:
    path=Path(temp)/'source.json'
    def plan():
        path.write_text(json.dumps(doc))
        return json.loads(subprocess.check_output([str(root/'target/release/afs-movie'),'audio-plan',str(path)]))
    assert plan()==[dict(begin=0,end=3,offset=-1)]
    main['layers'].append(dict(id='unused-input',visible=True,source='video'))
    assert len(plan())==2
    doc['extensions']={'org.aetherflow.audio-routing.v1':{'main':['sequence-layer']}}
    assert plan()==[dict(begin=0,end=3,offset=-1)]
    doc['extensions']={'org.aetherflow.picture-only.v1':{'main':True}}
    assert plan()==[]
    doc['activeComposition']='child'
    assert plan()==[dict(begin=0,end=4,offset=0)]
print('PASS: native nested trim plan, picture-only suppression, unrelated composition unchanged')
