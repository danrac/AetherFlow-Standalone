"""AFS-002 offline GPU evidence; requires actual Metal/D3D12 device access.
CPU fast validation is a separate prerequisite: tools/validate.py.
"""
from pathlib import Path
import datetime, hashlib, json, math, os, platform, re, subprocess, sys
from verify_png import decode, verify
ROOT=Path(__file__).resolve().parents[1]
os.chdir(ROOT)
OUT=ROOT/'out/gpu'; OUT.mkdir(parents=True,exist_ok=True)
commands=[]
def run(args,name):
    started=datetime.datetime.now(datetime.timezone.utc).isoformat()
    p=subprocess.run(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    (OUT/(name+'.stderr.log')).write_text(p.stderr)
    (OUT/(name+'.json')).write_text(p.stdout)
    commands.append(dict(argv=args,exit_code=p.returncode,start_utc=started))
    if p.returncode: raise RuntimeError(name+': '+p.stderr[-3000:])
    return json.loads(p.stdout)
def stats(xs):
    xs=sorted(xs)
    return dict(n=len(xs),median=xs[len(xs)//2] if len(xs)%2 else (xs[len(xs)//2-1]+xs[len(xs)//2])/2,p95=xs[math.ceil(.95*len(xs))-1],maximum=max(xs))
def sha(p):return hashlib.sha256(p.read_bytes()).hexdigest()
report=dict(task='AFS-002',status='running',date_utc=datetime.datetime.now(datetime.timezone.utc).isoformat(),commands=commands,hardware=dict(machine=platform.machine(),macos=platform.mac_ver()[0],cpu='Apple M4',physical_memory_bytes=34359738368,source='system_profiler observed; raw unique device identifiers omitted'),gates=dict(windows='not run',FP16='not run; optional',display_artist_acceptance='not run',release='not run'))
try:
    correctness=run(['/usr/bin/time','-l','target/release/afs-gpu','verify','out/gpu/frames'],'correctness')
    independent=verify(OUT/'frames')
    pngs=[]
    for f in [0,6,12,23]:
        a=decode(OUT/f'frames/stress-{f:04}-cpu.png');b=decode(OUT/f'frames/stress-{f:04}-gpu.png')
        assert a==b, f'Independent decoded PNG mismatch at {f}'
        pngs.append(dict(frame=f,pixels=a['width']*a['height'],status='all decoded channels exact'))
    (OUT/'independent-png.json').write_text(json.dumps(dict(control=independent,stress=pngs),indent=2))
    bench={}
    for scene in ['control','stress']:
        cold=[]
        for i in range(5):
            raw=run(['/usr/bin/time','-l','target/release/afs-gpu','bench',scene,'cold',f'out/gpu/{scene}-cold-{i}-export.png'],f'{scene}-cold-{i}')
            cold.extend(raw['samples'])
        raw=run(['/usr/bin/time','-l','target/release/afs-gpu','bench',scene,'warm',f'out/gpu/{scene}-warm-export.png'],f'{scene}-warm')
        warm=raw['samples']
        def summarize(samples):
            return dict(gpu_completed_ms=stats([s['gpu']['total_ms'] for s in samples]),cpu_ms=stats([s['cpu_ms'] for s in samples]),gpu_export_ms=stats([s['gpu_export_ms'] for s in samples]),cpu_export_ms=stats([s['cpu_export_ms'] for s in samples]),plan_ms=stats([s['gpu']['plan_ms'] for s in samples]),resources_upload_encode_submit_ms=stats([s['gpu']['resources_upload_encode_submit_ms'] for s in samples]),completion_copy_map_wait_ms=stats([s['gpu']['completion_copy_map_wait_ms'] for s in samples]),readback_materialize_ms=stats([s['gpu']['materialize_ms'] for s in samples]),png_encode_ms=stats([s['png_encode_ms'] for s in samples]),durable_file_ms=stats([s['durable_file_ms'] for s in samples]),max_explicit_gpu_resource_bytes=max(s['gpu']['explicit_gpu_resource_bytes'] for s in samples),max_cpu_readback_bytes=max(s['gpu']['cpu_readback_bytes'] for s in samples),max_raw_abs_error=max(s['comparison']['max_abs'] for s in samples))
        bench[scene]=dict(cold=summarize(cold),warm=summarize(warm),cold_entry_to_first_completed_ms=stats([s['first_completed_since_entry_ms'] for s in cold]))
    swap_before=subprocess.run(['/usr/sbin/sysctl','vm.swapusage'],capture_output=True,text=True).stdout.strip()
    soak=run(['/usr/bin/time','-l','target/release/afs-gpu','soak'],'soak')
    swap_after=subprocess.run(['/usr/sbin/sysctl','vm.swapusage'],capture_output=True,text=True).stdout.strip()
    report['soak']=dict(duration_ms=soak['duration_ms'],completed_frames=soak['completed_frames'],completed_render_ms=stats(soak['completed_render_ms']),device_errors=soak['device_errors'],system_swap_before=swap_before,system_swap_after=swap_after,swap_note='Whole-system snapshots; cannot attribute any change to this application. Not a leak proof or memory-pressure test.')
    peaks={}
    for p in OUT.glob('*.stderr.log'):
        match=re.search(r'(\d+)\s+maximum resident set size',p.read_text())
        if match:peaks[p.stem]=int(match[1])
    report.update(status='pass',correctness_cases=len(correctness['cases']),benchmark=bench,process_peak_rss_bytes=peaks,peak_note='macOS time -l process maximum RSS; includes CPU oracle, output encoding, driver and validation overhead; explicit GPU resources are logical bytes, not total driver physical allocation or additive dedicated VRAM on unified memory')
except Exception as e:
    report.update(status='fail',error=str(e))
finally:
    inventory={str(p.relative_to(ROOT)):sha(p) for p in sorted(ROOT.rglob('*')) if p.is_file() and not any(s in {'.git','.tooling','target','out','__pycache__'} for s in p.relative_to(ROOT).parts)}
    report['source_sha256']=hashlib.sha256(json.dumps(inventory,sort_keys=True).encode()).hexdigest()
    report['source_files']=inventory
    report['binary_sha256']=sha(ROOT/'target/release/afs-gpu')
    report['evidence_sha256']={str(p.relative_to(OUT)):sha(p) for p in sorted(OUT.rglob('*')) if p.is_file() and p.name not in {'validation-report.json','RESULT.md'}}
    (OUT/'validation-report.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({k:report[k] for k in ['task','status']},indent=2))
if report['status']!='pass': print(report.get('error'));sys.exit(1)
