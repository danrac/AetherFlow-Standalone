"""Developer provisioning from enrolled upstream sources; artists use Runtime Manager."""
from pathlib import Path
import argparse
import hashlib
import json
import subprocess

ROOT=Path(__file__).resolve().parents[2]


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--output-root',type=Path,required=True)
    args=parser.parse_args()
    output=args.output_root.resolve()
    output.mkdir(parents=True,exist_ok=True)
    records=json.loads((ROOT/'native/language/whisper-downloads.json').read_text())
    for record in records:
        relative=Path(record['path']).relative_to('models')
        asset=record['asset']
        target=output/relative
        target.parent.mkdir(parents=True,exist_ok=True)
        if not target.exists():
            temporary=target.with_suffix(target.suffix+'.part')
            if temporary.exists(): raise ValueError(f'Preserving previous partial download: {temporary}')
            subprocess.run(['/usr/bin/curl','--fail','--location','--proto','=https','--proto-redir','=https',
                '--connect-timeout','30','--max-time','600','--retry','2','--max-filesize',str(asset['bytes']),
                '--output',str(temporary),asset['url']],check=True)
            if temporary.stat().st_size!=asset['bytes'] or hashlib.file_digest(temporary.open('rb'),'sha256').hexdigest()!=asset['sha256']:
                temporary.unlink();raise ValueError(f'Upstream checksum mismatch: {asset["name"]}')
            temporary.rename(target)
        assert target.stat().st_size==asset['bytes'] and hashlib.file_digest(target.open('rb'),'sha256').hexdigest()==asset['sha256'],target
        print('Verified',relative,asset['sha256'],flush=True)
    (output/'download-evidence.json').write_text(json.dumps(records,indent=2)+'\n')


if __name__=='__main__':main()
