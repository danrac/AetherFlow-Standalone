"""Real, offline packaged inference; no test doubles and no private media."""
from pathlib import Path
import subprocess,json,time,re,os,tempfile,wave
root=Path(__file__).resolve().parents[2];fixture=root/'out/prototype/language-fixture'
worker=root/'out/language-runtime/afs-language/afs-language';models=root/'.tooling/language/models'
report={'status':'running','backend':'CPU int8, four threads','speech_model':'Whisper Tiny d90ca5fe','translation_model':'OPUS en-es 5bc4493d','checks':[]}
(fixture/'validation.json').write_text(json.dumps(report))
# Ground truth is this authored sentence, not output from the recognizer.
expected='hello world this is our shared story thank you for watching'.split()
def call(request,model_root=models):
 t=time.monotonic()
 p=subprocess.run([str(worker),str(model_root)],input=json.dumps(request),text=True,capture_output=True,env=dict(os.environ,HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1',PYTHONPATH='',VIRTUAL_ENV=''),timeout=120)
 events=[json.loads(line) for line in p.stdout.splitlines()]
 return events[-1],time.monotonic()-t,p.returncode
request={'version':1,'operation':'transcribe','path':str(fixture/'speech.aiff'),'start_ms':0,'end_ms':7000,'destination_ms':500}
r,seconds,code=call(request);assert code==0,r
result=r['result'];got=re.findall(r'\w+',' '.join(c['text'] for c in result['cues']).lower())
# Independent Levenshtein word error rate; require coverage of the entire phrase.
d=list(range(len(got)+1))
for i,a in enumerate(expected,1):
 n=[i]
 for j,b in enumerate(got,1):n.append(min(n[-1]+1,d[j]+1,d[j-1]+(a!=b)))
 d=n
wer=d[-1]/len(expected);assert wer<=0.15,(wer,got)
assert result['words'] and all(500<=w['start_ms']<=w['end_ms']<=7500 for w in result['words'])
(fixture/'speech-result.json').write_text(json.dumps(result,indent=2))
report['checks'].append({'name':'full spoken sentence','word_error_rate':wer,'elapsed_seconds':seconds,'word_count':len(got),'expected_word_count':len(expected)})
translation_request={'version':1,'operation':'translate','language':'en','cues':result['cues']}
r,seconds,code=call(translation_request);assert code==0,r
translated=r['result'];text=' '.join(c['text'] for c in translated['cues']).lower()
assert 'historia' in text and 'gracias' in text,text
assert [(c['id'],c['start_ms'],c['end_ms']) for c in translated['cues']]==[(c['id'],c['start_ms'],c['end_ms']) for c in result['cues']]
(fixture/'spanish-result.json').write_text(json.dumps(translated,indent=2))
report['checks'].append({'name':'separate translation','elapsed_seconds':seconds,'text':text,'timing_preserved':True,'quality_scope':'known phrase only, not a corpus accuracy benchmark'})
for change in [{'start_ms':8000,'end_ms':7000},{'end_ms':121000},{'path':str(fixture/'missing.wav')}]:
 r,_,code=call(dict(request,**change));assert code!=0 and 'error' in r,r
report['checks'].append({'name':'invalid range and missing source rejected','pass':True})
with tempfile.TemporaryDirectory() as empty:
 r,_,code=call(request,Path(empty));assert code!=0 and 'error' in r;assert list(Path(empty).iterdir())==[]
report['checks'].append({'name':'missing model fails without download','pass':True})
p=subprocess.Popen([str(worker),str(models)],stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
p.stdin.write(json.dumps(request)+'\n');p.stdin.close()
line=json.loads(p.stdout.readline());assert 'progress' in line,line
t=time.monotonic();p.kill();p.wait(timeout=2);report['checks'].append({'name':'kill during analysis','seconds_to_exit':time.monotonic()-t,'pass':True})

# Independent PCM ground truth: a known sample sequence and exact source trim.
import struct,math
samples=[round(12000*math.sin(2*math.pi*440*i/16000)) for i in range(16000)]
with wave.open(str(fixture/'timing.wav'),'wb') as f:
 f.setparams((1,2,16000,0,'NONE','not compressed'));f.writeframes(struct.pack('<16000h',*samples))
p=subprocess.run([str(models.parent/'afs-movie'),'speech-pcm',str(fixture/'timing.wav'),'250','750'],capture_output=True,check=True)
actual=struct.unpack('<8000f',p.stdout);error=max(abs(a-b/32768.) for a,b in zip(actual,samples[4000:12000]));assert error<0.00005,error
report['checks'].append({'name':'exact 16 kHz source trim','max_sample_error':error,'tolerance':0.00005})
r,seconds,code=call(dict(request,path=str(fixture/'speech-delayed.mov'),start_ms=0,end_ms=6000,destination_ms=0))
assert code==0,r
video_result=r['result'];assert 800<=video_result['words'][0]['start_ms']<=1400,video_result
assert re.findall(r'\w+',' '.join(c['text'] for c in video_result['cues']).lower())==expected,video_result
report['checks'].append({'name':'MOV AAC speech with authored one-second audio delay','first_word_ms':video_result['words'][0]['start_ms'],'tolerance_ms':[800,1400],'elapsed_seconds':seconds})
report['status']='pass'
(fixture/'validation.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps(report,indent=2))
