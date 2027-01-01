"""AFS-002 offline GPU evidence; requires actual Metal/D3D12 device access.
CPU fast validation is a separate prerequisite: tools/validate.py.
"""
from pathlib import Path
import datetime, hashlib, json, math, os, platform, re, shlex, subprocess, sys, tempfile
from source_inventory import source_paths
from verify_png import decode, verify
ROOT=Path(__file__).resolve().parents[1]
if '--migration' in sys.argv[1:]:
    migration_args = [arg for arg in sys.argv[1:] if arg != '--migration']
    raise SystemExit(subprocess.call(
        [sys.executable, str(ROOT/'tools'/'validate_gpu_migration.py'), *migration_args],
        cwd=ROOT,
    ))
os.chdir(ROOT)
if sys.platform == 'win32':
    from validate_windows_gpu import main as windows_main
    raise SystemExit(windows_main())
OUT=ROOT/'out/gpu'; OUT.mkdir(parents=True,exist_ok=True)
commands=[]

def is_hardware_unavailable(message):
    """Return true only for an environment with no usable native GPU adapter.

    A missing Metal/DX12 adapter is an honest validation limitation on a
    headless host.  It must not be reported as a renderer or shader failure;
    the CPU/reference gates still run independently in tools/validate.py.
    """
    text = str(message).lower()
    markers = (
        'no macos/metal adapter',
        'no windows/dx12 adapter',
        'no metal adapter',
        'no dx12 adapter',
        'no native gpu adapter',
        'real metal/d3d12 gpu required',
        'no suitable adapter',
    )
    return any(marker in text for marker in markers)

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
    wan_python = ROOT / '.tooling/generation/venv/bin/python'
    if wan_python.is_file():
        attention = subprocess.run([str(wan_python), 'tools/generation/test_wan_attention.py'], capture_output=True, text=True)
        (OUT/'wan-attention.stdout.log').write_text(attention.stdout)
        (OUT/'wan-attention.stderr.log').write_text(attention.stderr)
        if attention.returncode:
            raise RuntimeError('WAN attention oracle failed: ' + attention.stderr[-2000:])
        report['wan_attention'] = dict(status='not_run' if 'skipped=' in attention.stderr else 'pass', scope='FP32/BF16 independent query-chunk math, production processor callsite and refusal; not full model qualification')
    else:
        report['wan_attention'] = dict(status='not_run', reason='Pinned WAN development Python is unavailable')
    fast_python = os.environ.get('AETHERFLOW_WAN_FAST_PYTHON')
    if fast_python:
        fast_attention = subprocess.run([fast_python, 'tools/generation/test_wan_attention.py'], capture_output=True, text=True)
        (OUT/'wan-fast-attention.stdout.log').write_text(fast_attention.stdout)
        (OUT/'wan-fast-attention.stderr.log').write_text(fast_attention.stderr)
        if fast_attention.returncode:
            raise RuntimeError('WAN fast attention oracle failed: ' + fast_attention.stderr[-2000:])
        report['wan_fast_attention'] = dict(status='not_run' if 'skipped=' in fast_attention.stderr else 'pass', scope='native fast sampling runtime; FP32/BF16 independent attention oracle and production WAN attention callsite; not full-model quality qualification')
        compilation = subprocess.run([fast_python, 'tools/generation/test_wan_compilation.py'], capture_output=True, text=True)
        (OUT/'wan-compilation.stdout.log').write_text(compilation.stdout)
        (OUT/'wan-compilation.stderr.log').write_text(compilation.stderr)
        if compilation.returncode:
            raise RuntimeError('WAN compilation oracle failed: ' + compilation.stderr[-2000:])
        report['wan_compilation'] = dict(status='not_run' if 'skipped=' in compilation.stderr else 'pass', scope='independent rounded-input attention and FP32 normalization/modulation math on compiled MPS; not full-model qualification')
    else:
        report['wan_fast_attention'] = dict(status='not_run', reason='Set AETHERFLOW_WAN_FAST_PYTHON to qualify the isolated sampling runtime')
        report['wan_compilation'] = dict(status='not_run', reason='Set AETHERFLOW_WAN_FAST_PYTHON to qualify compilation')
    fastmetal_python = os.environ.get('AETHERFLOW_WAN_FASTMETAL_PYTHON')
    if fastmetal_python:
        result = subprocess.run([fastmetal_python, 'tools/generation/test_wan_fastmetal_gpu.py'], capture_output=True, text=True)
        (OUT/'wan-fastmetal.stdout.log').write_text(result.stdout)
        (OUT/'wan-fastmetal.stderr.log').write_text(result.stderr)
        if result.returncode:
            raise RuntimeError('FastMetal numerical oracle failed: ' + result.stderr[-2000:])
        report['wan_fastmetal'] = dict(status='not_run' if 'skipped=' in result.stderr else 'pass', scope='independent INT8 unpack/projection, FP32-sensitive normalization, dense attention, prescribed warped DMD update, and first-image-latent/zero-token-timestep callsite; not full-model quality equivalence')
    else:
        report['wan_fastmetal'] = dict(status='not_run', reason='Set AETHERFLOW_WAN_FASTMETAL_PYTHON to qualify the local MLX runtime')
    creative_args=['sh','tools/cargo.sh','test','--offline','--locked','--test','creative_control']
    with tempfile.TemporaryDirectory(prefix='creative-gpu-runner-',dir=OUT) as runner_dir:
        if sys.platform=='darwin':
            runner=shlex.join([sys.executable,str(ROOT/'tools/macos_test_runner.py'),runner_dir])
            for target in ['aarch64-apple-darwin','x86_64-apple-darwin']:
                creative_args.extend(['--config',f'target.{target}.runner={json.dumps(runner)}'])
        creative_args.extend(['--','--ignored'])
        creative=subprocess.run(creative_args,capture_output=True,text=True)
    (OUT/'creative-control.stdout.log').write_text(creative.stdout)
    (OUT/'creative-control.stderr.log').write_text(creative.stderr)
    commands.append(dict(argv=creative_args,exit_code=creative.returncode))
    if creative.returncode or '3 passed' not in creative.stdout:
        raise RuntimeError('creative-control native GPU transaction fixture: '+creative.stderr[-3000:]+creative.stdout[-1500:])
    report['creative_control']=dict(status='pass',scope='general native text/shape/keyframe scratch render, autonomous validation gate, atomic commit/history/save/reopen, independent exact contact-sheet cell/alpha oracle, and editable native path pixel oracle; subjective creative quality requires benchmark review')
    correctness=run(['/usr/bin/time','-l','target/release/afs-gpu','verify','out/gpu/frames'],'correctness')
    report['luma_key']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','verify_luma','--','out/gpu/luma-key'],'luma-key')
    report['mesh_scene']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','verify_scene_gpu','--','out/gpu/mesh-scenes'],'mesh-scene')
    report["mesh_textures"]=run(["sh","tools/cargo.sh","run","--release","--offline","--locked","--example","textured_mesh","--","out/prototype/textured-mesh"],"mesh-textures")
    report['material_maps']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','material_maps','--','out/prototype/material-maps'],'material-maps')
    report['normal_maps']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','normal_maps','--','out/prototype/normal-maps'],'normal-maps')
    font=os.environ.get('AFS_TEST_FONT','/System/Library/Fonts/Supplemental/Arial.ttf')
    report['preview_quality']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','preview_quality'],'preview-quality')
    report['modifiers3d']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','modifiers3d'],'modifiers3d')
    report['live_text3d']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','live_text3d','--','out/gpu/live-text3d',font],'live-text3d') if Path(font).is_file() else dict(status='not_run',reason='Set AFS_TEST_FONT to a licensed installed font')
    report['beveled_text3d']=run(['sh','tools/cargo.sh','run','--release','--offline','--locked','--example','live_text3d','--','out/gpu/beveled-text3d',font,'--bevel'],'beveled-text3d') if Path(font).is_file() else dict(status='not_run',reason='Licensed font unavailable')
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
    message = str(e)
    if is_hardware_unavailable(message):
        report.update(
            status='not_run',
            reason=message,
            hardware_gpu='unavailable',
            fallback='CPU/reference validation remains available; native Metal/DX12 comparison requires an adapter',
        )
    else:
        report.update(status='fail',error=message)
finally:
    inventory={p.relative_to(ROOT).as_posix():sha(p) for p in source_paths(ROOT)}
    report['source_sha256']=hashlib.sha256(json.dumps(inventory,sort_keys=True).encode()).hexdigest()
    report['source_files']=inventory
    report['binary_sha256']=sha(ROOT/'target/release/afs-gpu')
    report['evidence_sha256']={str(p.relative_to(OUT)):sha(p) for p in sorted(OUT.rglob('*')) if p.is_file() and p.name not in {'validation-report.json','RESULT.md'}}
    (OUT/'validation-report.json').write_text(json.dumps(report,indent=2)+'\n')
print(json.dumps({k:report[k] for k in ['task','status']},indent=2))
if report['status']=='fail':
    print(report.get('error'))
    sys.exit(1)
if report['status']=='not_run':
    print(report.get('reason'))
    sys.exit(0)
