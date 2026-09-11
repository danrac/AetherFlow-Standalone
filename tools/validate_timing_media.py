"""Verify delayed, trimmed, and nested audio against decoded PCM measurements."""
from pathlib import Path
import json,subprocess,uuid,wave,struct,math
ROOT=Path(__file__).resolve().parents[1]
OUT=ROOT/'out/prototype'/('timing-media-'+uuid.uuid4().hex[:8]);OUT.mkdir()
def run(*args):return subprocess.run([str(x) for x in args],cwd=ROOT,check=True,capture_output=True,text=True)
base=json.loads((ROOT/'examples/media-playground.json').read_text());c=base['compositions'][0];base['compositions']=[c];c['width']=16;c['height']=16
c['layers']=[c['layers'][0],c['layers'][-1]];c['layers'][0]['size']=[16,16];c['layerOrder']=[l['id'] for l in c['layers']]
base['assets']=[a for a in base['assets'] if a['type']=='audio'];base['assets'][0]['path']=str(ROOT/'examples/media/Soft Chord.wav')
base['requiredFeatures'].append('layer-timing.v1')
a=c['layers'][-1];a['opacity']=1.;a['tracks']=[];a['timing']={'start':{'num':1,'den':1},'inPoint':{'num':1,'den':1},'outPoint':{'num':2,'den':1}}
with wave.open(str(ROOT/'examples/media/Soft Chord.wav')) as source_wave:
 source_wave.setpos(12000)
 pcm=struct.unpack('<24000h',source_wave.readframes(24000))
 expected_rms=math.sqrt(sum((v/32768)**2 for v in pcm)/len(pcm))
reports=[]
for label,first,last,active in [('before',0,11,False),('during',30,41,True),('after',60,71,False)]:
 p=OUT/(label+'.json');p.write_text(json.dumps(base));seq=OUT/label
 run(ROOT/'target/release/afs','sequence',p,'--frames',f'{first}:{last}','--output',seq)
 movie=OUT/(label+'.mp4');run(ROOT/'target/release/afs-movie','encode',seq,movie)
 result=OUT/(label+'-audio.json')
 probe=json.loads(run(ROOT/'target/release/afs-movie','probe',movie).stdout)
 if probe['audio']:
  run(ROOT/'target/release/afs-movie','inspect-audio',movie,result);data=json.loads(result.read_text())
 else:data={'rms':0.,'audioTrack':False}
 assert (abs(data['rms']-expected_rms)<0.0003 if active else data['rms']<.0001),data
 reports.append(dict(window=label,measurement=data))
# Nest the same child one second later: sound must move from 1..2 to 2..3 seconds.
import copy
child=copy.deepcopy(c);child['id']='child';child['name']='Delayed child';child['layers']=[a];child['layerOrder']=[a['id']]
parent=copy.deepcopy(c['layers'][0]);parent.update(id='nested',source='child',timing={'start':{'num':1,'den':1},'inPoint':{'num':1,'den':1},'outPoint':{'num':4,'den':1}})
c['layers']=[c['layers'][0],parent];c['layerOrder']=[l['id'] for l in c['layers']];base['compositions'].append(child)
for label,first,last,active in [('nested-before',30,41,False),('nested-during',54,65,True)]:
 p=OUT/(label+'.json');p.write_text(json.dumps(base));seq=OUT/label
 run(ROOT/'target/release/afs','sequence',p,'--frames',f'{first}:{last}','--output',seq)
 movie=OUT/(label+'.mp4');run(ROOT/'target/release/afs-movie','encode',seq,movie)
 result=OUT/(label+'-audio.json')
 probe=json.loads(run(ROOT/'target/release/afs-movie','probe',movie).stdout)
 if probe['audio']:
  run(ROOT/'target/release/afs-movie','inspect-audio',movie,result);data=json.loads(result.read_text())
 else:data={'rms':0.,'audioTrack':False}
 assert (abs(data['rms']-expected_rms)<0.0003 if active else data['rms']<.0001),data
 reports.append(dict(window=label,measurement=data))
result=dict(status='pass',reports=reports,scope='PCM measurements of export windows before, inside, and after delayed clips; nested source offsets. Device audibility not asserted.')
(ROOT/'out/prototype/timing-media-validation.json').write_text(json.dumps(result,indent=2)+'\n');print(json.dumps(result))
