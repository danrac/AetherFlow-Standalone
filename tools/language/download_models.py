"""Explicit developer provisioning only; never invoked by project loading."""
import hashlib,json,urllib.request
from pathlib import Path
root=Path(__file__).resolve().parents[2]/'.tooling/language/models'
models=[('Systran/faster-whisper-tiny','d90ca5fe260221311c53c58e660288d3deb8d356','whisper-tiny',['README.md','config.json','model.bin','tokenizer.json','vocabulary.txt']),('Helsinki-NLP/opus-mt-en-es','5bc4493d463cf000c1f0b50f8d56886a392ed4ab','opus-source',['README.md','config.json','pytorch_model.bin','source.spm','target.spm','tokenizer_config.json','vocab.json'])]
manifest=[]
for repo,revision,name,files in models:
 p=root/name;p.mkdir(parents=True,exist_ok=True)
 record={'source':repo,'revision':revision,'files':{}}
 for filename in files:
  target=p/filename
  if not target.exists():
   print('Download',repo,filename,flush=True)
   tmp=target.with_suffix(target.suffix+'.part')
   urllib.request.urlretrieve(f'https://huggingface.co/{repo}/resolve/{revision}/{filename}',tmp);tmp.replace(target)
  record['files'][filename]={'bytes':target.stat().st_size,'sha256':hashlib.sha256(target.read_bytes()).hexdigest()}
 manifest.append(record)
(root/'sources.json').write_text(json.dumps(manifest,indent=2)+'\n')
