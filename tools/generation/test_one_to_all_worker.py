"""Meaningful stdlib request/snapshot/PTS/codec/lifecycle oracles; no inference."""
import copy
from fractions import Fraction
import hashlib
import importlib.util
import json
import os
from pathlib import Path
import shutil
import stat
import struct
import subprocess
import sys
import tempfile
import time
import unittest
from unittest import mock
import zipfile
import zlib

# Resolve the checkout from this canonical test file, never the launch CWD or
# an installed/diagnostic copy on sys.path. The same suite runs via validate.py.
ROOT=Path(__file__).resolve().parents[2]
HERE=ROOT/'tools/generation'
def module(name):
    spec=importlib.util.spec_from_file_location(name,HERE/(name+'.py'));value=importlib.util.module_from_spec(spec);spec.loader.exec_module(value);return value
media=module('one_to_all_media');worker=module('one_to_all_worker')
POSIX_SNAPSHOT = unittest.skipIf(os.name == 'nt' and not hasattr(os, 'O_NOFOLLOW'),
                                 'The pinned One-to-All snapshot helper requires POSIX O_NOFOLLOW')

def source(path,kind,width=16,height=12):
    return dict(asset_id=kind,path=str(path),kind=kind,width=width,height=height,identity=media.identity(path.stat()))

def request(image,video):
    return dict(protocol=1,operation='one_to_all_generate',prompt='',seed=42,width=384,height=512,video=dict(frames=25,fps=24),motion=dict(start_frame=0,end_frame=40,subject_bbox=[0,0,1,1]),reference_subject_bbox=[0,0,1,1],reference_pose_mode='automatic',reference_pose=None,reference=source(image,'image'),motion_source=source(video,'video'))

def png(path,width=16,height=12):
    def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
    path.write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',width,height,8,2,0,0,0))+chunk(b'IDAT',zlib.compress((b'\0'+b'\x40\x80\xc0'*width)*height))+chunk(b'IEND',b''))

class Contracts(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory();self.root=Path(self.tmp.name).resolve();self.image=self.root/'ref.png';self.video=self.root/'motion.mp4';png(self.image);self.video.write_bytes(b'codec-fixture-placeholder');self.request=request(self.image,self.video)
    def tearDown(self):self.tmp.cleanup()
    def test_empty_prompt_and_strict_recipe(self):
        self.assertEqual(worker.validate_request(self.request)['prompt'],'')
        for route,value in [('protocol',True),('width',512),('seed',-1),('unknown',1)]:
            q=copy.deepcopy(self.request);q[route]=value
            with self.assertRaises(ValueError):worker.validate_request(q)
        for field,value in [('frames',17),('fps',30)]:
            q=copy.deepcopy(self.request);q['video'][field]=value
            with self.assertRaises(ValueError):worker.validate_request(q)
    def test_missing_joint_data_is_never_filled(self):
        body=[dict(position=[0,0],visible=False,confidence=0) for _ in range(18)]
        body[1]=dict(position=[.5,.5],visible=True,confidence=.7)
        q=copy.deepcopy(self.request);q['reference_pose_mode']='manual_imported';q['reference_pose']=dict(reference_image_sha256=hashlib.sha256(self.image.read_bytes()).hexdigest(),body=body)
        worker.validate_request(q);self.assertEqual(q['reference_pose']['body'][0],body[0])
        q['reference_pose']['body'][0]['position']=[.1,0]
        with self.assertRaises(ValueError):worker.validate_request(q)
    def test_stale_sources_refuse(self):
        self.image.write_bytes(b'changed')
        with self.assertRaises(ValueError):worker.validate_request(self.request)

    def test_symlink_sources_refuse(self):
        link = self.root / 'link.png'
        try:
            link.symlink_to(self.image)
        except OSError as exc:
            if getattr(exc, 'winerror', None) == 1314:
                self.skipTest('Windows account lacks symlink creation privilege (WinError 1314)')
            raise
        q = copy.deepcopy(self.request)
        q['reference']['path'] = str(link)
        with self.assertRaises(ValueError):worker.validate_request(q)

    @unittest.skipUnless(os.name == 'nt' and not hasattr(os, 'O_NOFOLLOW'),
                         'Windows without POSIX O_NOFOLLOW')
    def test_unsupported_snapshot_stops_before_open_or_publication(self):
        # The hash-pinned helper cannot safely open a source on this host.
        # Verify that it never falls back to opening it without O_NOFOLLOW.
        existing = self.root / 'existing.png'
        existing.write_bytes(b'keep')
        fresh = self.root / 'fresh.png'
        for target in (existing, fresh):
            with self.subTest(target=target), mock.patch.object(media.os, 'open', wraps=os.open) as opened:
                with self.assertRaisesRegex(AttributeError, 'O_NOFOLLOW'):
                    media.snapshot(self.request['reference'], target)
                opened.assert_not_called()
        self.assertFalse(fresh.exists())
        self.assertEqual(existing.read_bytes(), b'keep')

    @POSIX_SNAPSHOT
    def test_snapshot_is_exact_and_rejects_changed_admission(self):
        copied=self.root/'snapshot.png';result=media.snapshot(self.request['reference'],copied)
        self.assertEqual(copied.read_bytes(),self.image.read_bytes());self.assertEqual(result['sha256'],hashlib.sha256(copied.read_bytes()).hexdigest())
        q=copy.deepcopy(self.request['reference']);q['identity']['inode']+=1
        with self.assertRaises(ValueError):media.snapshot(q,self.root/'refused.png')
        self.assertFalse((self.root/'refused.png').exists())
    @POSIX_SNAPSHOT
    def test_mid_copy_mutation_refuses_and_removes_partial(self):
        original=os.read;changed=[False]
        def mutate(fd,count):
            data=original(fd,count)
            if not changed[0]:changed[0]=True;self.image.write_bytes(b'changed-during-snapshot')
            return data
        with mock.patch.object(media.os,'read',side_effect=mutate):
            with self.assertRaises(ValueError):media.snapshot(self.request['reference'],self.root/'partial.png')
        self.assertFalse((self.root/'partial.png').exists())
    @POSIX_SNAPSHOT
    def test_snapshot_never_overwrites_or_deletes_existing_target(self):
        target=self.root/'existing.png';target.write_bytes(b'keep-existing')
        with self.assertRaises(FileExistsError):media.snapshot(self.request['reference'],target)
        self.assertEqual(target.read_bytes(),b'keep-existing')
    def test_invalid_request_creates_no_job_files(self):
        q=copy.deepcopy(self.request);q['protocol']=2;job=self.root/'must-not-exist'
        result=subprocess.run([sys.executable,'-I','-B',str(HERE/'one_to_all_worker.py'),str(self.root),str(job)],input=json.dumps(q).encode(),capture_output=True,timeout=10)
        self.assertNotEqual(result.returncode,0);self.assertIn('error',json.loads(result.stdout));self.assertFalse(job.exists())
    def test_zip_inventory_traversal_and_links(self):
        archive=self.root/'core.zip'
        with zipfile.ZipFile(archive,'w') as z:z.writestr('package/test.py',b'pass\n')
        with mock.patch.object(worker,'CORE_SHA',worker.digest(archive)),mock.patch.object(worker,'CORE_FILES',{'package/test.py':hashlib.sha256(b'pass\n').hexdigest()}):worker.verify_core(archive)
        for path,mode in [('../escape.py',stat.S_IFREG|0o600),('link.py',stat.S_IFLNK|0o777)]:
            with zipfile.ZipFile(archive,'w') as z:
                item=zipfile.ZipInfo(path);item.external_attr=mode<<16;z.writestr(item,b'x')
            with mock.patch.object(worker,'CORE_SHA',worker.digest(archive)),mock.patch.object(worker,'CORE_FILES',{path:hashlib.sha256(b'x').hexdigest()}):
                with self.assertRaises(ValueError):worker.verify_core(archive)
    def test_stage_timeout_kills_child(self):
        started=time.monotonic()
        with self.assertRaises(TimeoutError):worker.run_stage([sys.executable,'-c','import time;time.sleep(60)'],self.root,'timeout',time.monotonic()+.1)
        self.assertLess(time.monotonic()-started,5)
    def test_text_exact_negative_and_inert_quoted_positive(self):
        q=copy.deepcopy(self.request);q['prompt']='a "quoted" prompt\nwith newline'
        text=worker.text_program(self.root/'model.gguf',q,self.root)
        self.assertIn(json.dumps(worker.NEGATIVE),text);self.assertIn(json.dumps(q['prompt']),text)
        self.assertNotIn('\nwith newline',text)
    def test_fast_pose_dependencies_are_required_only_in_fast_runtime(self):
        for fast in (False,True):
            versions=dict(worker.VERSIONS,torch='2.15.0' if fast else '2.5.1')
            if fast:versions.update(worker.POSE_VERSIONS)
            payload={'python':[3,12],'packages':versions}
            with mock.patch.object(media,'capture',return_value=json.dumps(payload).encode()):
                self.assertEqual(worker.check_runtime(Path('/unused/python'),fast,media),payload)
            if fast:
                payload['packages']['timm']='changed'
                with mock.patch.object(media,'capture',return_value=json.dumps(payload).encode()):
                    with self.assertRaises(ValueError):worker.check_runtime(Path('/unused/python'),fast,media)

class PTS(unittest.TestCase):
    def test_nearest_original30fps_exact_ties_not_retimed(self):
        stamps=[Fraction(i,30) for i in range(90)];selected=media.select_pts(stamps,10,50)
        expected=[min(range(10,51),key=lambda j:(abs(stamps[j]-(stamps[10]+Fraction(i,24))),j)) for i in range(25)]
        self.assertEqual([x['source_frame'] for x in selected['frames']],expected)
        self.assertEqual(Fraction(selected['frames'][-1]['target_pts'])-Fraction(selected['frames'][0]['target_pts']),1)
        self.assertEqual(Fraction(selected['maximum_absolute_pts_error']),Fraction(1,60))
    def test12fps_duplicates_are_disclosed(self):
        selected=media.select_pts([Fraction(i,12) for i in range(30)],0,20)
        self.assertTrue(selected['duplicate_output_indices']);self.assertEqual(selected['frames'][1]['source_frame'],0)
        self.assertEqual(Fraction(selected['maximum_absolute_pts_error']),Fraction(1,24))
    def test_vfr_jitter_selects_nearest_pts(self):
        stamps=[Fraction(i,30)+Fraction((i%3)-1,1000) for i in range(80)]
        selected=media.select_pts(stamps,4,60)
        for i,frame in enumerate(selected['frames']):
            target=stamps[4]+Fraction(i,24);expected=min(range(4,61),key=lambda j:(abs(stamps[j]-target),j))
            self.assertEqual(frame['source_frame'],expected)
    def test_insufficient_support_gaps_and_bad_timestamps_refuse(self):
        for stamps,start,end in [([Fraction(i,30) for i in range(20)],0,19),([Fraction(i,30) for i in range(10)]+[Fraction(i,30)+1 for i in range(10,60)],0,59),([Fraction(0),Fraction(0),Fraction(2)],0,2)]:
            with self.assertRaises(ValueError):media.select_pts(stamps,start,end)

class CodecOracle(unittest.TestCase):
    def test_actual_run_reaches_verified_completion_with_real_movie_fixture(self):
        ffmpeg=next((p for p in [Path('/opt/homebrew/bin/ffmpeg'),Path('/usr/local/bin/ffmpeg')] if p.is_file() and p.with_name('ffprobe').is_file()),None)
        if ffmpeg is None:self.skipTest('Production paired FFmpeg/FFprobe unavailable')
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();image=root/'ref.png';png(image)
            source_video=root/'source.mkv'
            subprocess.run([str(ffmpeg),'-v','error','-f','lavfi','-i','color=c=red:s=16x12:r=30',
                            '-frames:v','60','-c:v','ffv1',str(source_video)],check=True,timeout=20)
            # Independent codec oracle: this is a named TEST fixture, never an
            # inference fallback. Only NN/text stage boundaries are simulated.
            for count,accepted in [(25,True),(24,False)]:
                fixture=root/('fixture'+str(count)+'.mp4')
                subprocess.run([str(ffmpeg),'-v','error','-f','lavfi','-i','color=c=blue:s=384x512:r=24',
                                '-frames:v',str(count),'-c:v','libx264','-pix_fmt','yuv420p',str(fixture)],check=True,timeout=20)
                job=root/('job'+str(count));q=request(image,source_video);calls=[]
                def stage_boundary(command,owned_job,name,deadline,structured=True):
                    calls.append(name)
                    if name=='decode':shutil.copyfile(fixture,owned_job/'result.mp4')
                def extracted_core(archive,owned_job):(owned_job/'core').mkdir()
                # Keep real prepare_job(), snapshots, exact PTS codec selection,
                # run() sequencing, final FFprobe, digest, receipt and result event.
                with mock.patch.object(worker,'load_media_helper',return_value=media), \
                     mock.patch.object(worker,'verify_core'),mock.patch.object(worker,'verify_dependencies'), \
                     mock.patch.object(worker,'runtime_python',return_value=Path(sys.executable)), \
                     mock.patch.object(worker,'check_runtime',return_value={'test':'dependency-admission boundary'}), \
                     mock.patch.object(worker,'extract_core',side_effect=extracted_core), \
                     mock.patch.object(worker,'run_stage',side_effect=stage_boundary),mock.patch.object(worker,'emit') as emitted:
                    if accepted:
                        worker.run(root,job,q)
                        receipt=json.loads((job/'receipt.json').read_text())
                        self.assertEqual(receipt['sha256'],hashlib.sha256(fixture.read_bytes()).hexdigest())
                        self.assertEqual(receipt['request'],q)
                        self.assertEqual(receipt['steps'],30)
                        self.assertEqual(len(receipt['media']['frames']),25)
                        self.assertEqual(emitted.call_args.kwargs['result']['file'],'result.mp4')
                    else:
                        with self.assertRaisesRegex(ValueError,'result dimensions, count or frame rate'):
                            worker.run(root,job,q)
                        self.assertFalse((job/'receipt.json').exists())
                        self.assertFalse(any('result' in call.kwargs for call in emitted.call_args_list))
                self.assertEqual(calls,['pose','text','encode','sample','decode'])

    def test_unique_ffmpeg_selection_matches_original_frame_value(self):
        ffmpeg=shutil.which('ffmpeg')
        if not ffmpeg:self.skipTest('FFmpeg unavailable')
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary).resolve();video=root/'known.mkv'
            # Explicit named CPU codec fixture, each original frame has a unique
            # lossless constant RGB byte value. No production pixel path uses it.
            raw=b''.join(bytes([i])*16*12*3 for i in range(60))
            subprocess.run([ffmpeg,'-v','error','-f','rawvideo','-pix_fmt','rgb24','-s','16x12','-r','30','-i','pipe:0','-c:v','ffv1','-pix_fmt','bgr0',str(video)],input=raw,check=True,timeout=20)
            info,pts=media.probe(Path(ffmpeg).with_name('ffprobe'),video,True)
            selected=media.select_pts(pts,10,50);motion=dict(file=str(video),width=16,height=12)
            media.decode_selected(ffmpeg,motion,selected,root)
            for frame in selected['frames']:
                self.assertEqual((root/frame['raw_file']).read_bytes(),bytes([frame['source_frame']])*16*12*3)

if __name__=='__main__':unittest.main()
