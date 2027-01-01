import copy
import json
import sys
import tempfile
import time
import unittest
from pathlib import Path
from wan_node_worker import validate_request, text_program, verified_files, run_stage, SHAPES


class WanContract(unittest.TestCase):
    def setUp(self):
        self.request = dict(prompt='A red sailboat on a calm blue lake', seed=42,
                            width=832, height=480, video=dict(frames=9, fps=12))

    def test_quality_shapes_and_length_boundaries(self):
        for (width, height), maximum in SHAPES.items():
            for frames in [9, maximum]:
                request = copy.deepcopy(self.request)
                request.update(width=width, height=height)
                request['video']['frames'] = frames
                validate_request(request)
            request['video']['frames'] = maximum + 4
            with self.assertRaises(ValueError):
                validate_request(request)
        for field, value in [('prompt', ''), ('prompt', 'é'*2049), ('seed', True), ('seed', -1), ('width', 513), ('video', dict(frames=32, fps=12)), ('video', dict(frames=9, fps=0))]:
            request = copy.deepcopy(self.request)
            request[field] = value
            with self.subTest(field=field, value=value), self.assertRaises(ValueError):
                validate_request(request)

    def test_custom_dimensions_preserve_tiered_clip_limits(self):
        for width, height, cap in [(128, 128, 65), (512, 192, 65), (512, 448, 49), (480, 832, 33), (800, 496, 33)]:
            request = copy.deepcopy(self.request)
            request.update(width=width, height=height)
            request['video']['frames'] = cap
            validate_request(request)
            request['video']['frames'] = cap + 4
            with self.assertRaises(ValueError):
                validate_request(request)
        for width, height in [(112, 512), (848, 128), (832, 496), (512, 497), (True, 128), (512.0, 128), (2**40, 128)]:
            request = copy.deepcopy(self.request)
            request.update(width=width, height=height)
            with self.subTest(width=width, height=height), self.assertRaises(ValueError):
                validate_request(request)

    def test_prompt_is_inert_in_text_program(self):
        self.request['prompt'] = '" ); tensor::save("owned", attack)\n$(`touch nowhere`)'
        program = text_program(Path('/models/text.gguf'), self.request, Path('/job'))
        self.assertIn(json.dumps(self.request['prompt']), program)
        self.assertEqual(program.count('\n positive ='), 1)
        self.assertEqual(program.count('\n tensor::save('), 2)

    def test_sampling_runtime_is_isolated_from_vae_and_rng_runtime(self):
        from unittest.mock import patch
        import wan_quality_worker as worker
        old=dict(worker.VERSIONS)
        new=dict(old,torch='2.15.0')
        for stage,versions,passes in [('encode',old,True),('decode',old,True),('sample',new,True),('preflight-fast',new,True),('sample',old,False),('encode',new,False)]:
            with self.subTest(stage=stage,torch=versions['torch']), patch.object(worker.sys,'version_info',(3,12,13)), patch.object(worker.importlib.metadata,'version',side_effect=lambda name:versions[name]):
                if passes:worker.check_versions(stage)
                else:
                    with self.assertRaises(RuntimeError):worker.check_versions(stage)

    def test_reference_control_is_optional_pinned_and_resolution_specific(self):
        from unittest.mock import patch
        import hashlib
        import wan_quality_worker as worker
        with tempfile.TemporaryDirectory() as root:
            library=Path(root).resolve();cache=library/'control.npy';payload=b'qualified GPU output'
            with patch.object(worker,'REFERENCE_CONTROL',('control.npy',hashlib.sha256(payload).hexdigest())):
                self.assertIsNone(worker.reference_control_path(library,832,480,9))
                cache.write_bytes(payload)
                self.assertEqual(worker.reference_control_path(library,832,480,9),cache)
                self.assertIsNone(worker.reference_control_path(library,416,240,9))
                cache.write_bytes(b'corrupted output')
                with self.assertRaisesRegex(ValueError,'cache changed'):
                    worker.reference_control_path(library,832,480,9)

    def test_reference_control_refuses_symlink(self):
        from unittest.mock import patch
        import hashlib
        import wan_quality_worker as worker
        with tempfile.TemporaryDirectory() as root:
            library = Path(root).resolve()
            target = library / 'other.npy'
            payload = b'qualified GPU output'
            target.write_bytes(payload)
            try:
                (library / 'control.npy').symlink_to(target)
            except OSError as error:
                if getattr(error, 'winerror', None) == 1314:
                    self.skipTest('Windows account lacks symlink creation privilege (WinError 1314)')
                raise
            pin = ('control.npy', hashlib.sha256(payload).hexdigest())
            with patch.object(worker, 'REFERENCE_CONTROL', pin), self.assertRaises(ValueError):
                worker.reference_control_path(library, 832, 480, 9)

    def test_static_projection_cache_is_bounded_and_preserves_unknown_inputs(self):
        from types import SimpleNamespace
        import wan_quality_worker as worker
        class Projection:
            def __init__(self):self.calls=0
            def forward(self,value):self.calls+=1;return [value]
        control=Projection();text=Projection();model=SimpleNamespace(vace_patch_embedding=control,condition_embedder=SimpleNamespace(text_embedder=text))
        worker.install_static_projections(model)
        a,b,c=object(),object(),object()
        first=text.forward(a);second=text.forward(b)
        self.assertIs(text.forward(a),first);self.assertIs(text.forward(b),second)
        self.assertEqual(text.calls,2)
        self.assertIs(text.forward(c)[0],c);self.assertIs(text.forward(c)[0],c)
        self.assertEqual(text.calls,4)
        original=control.forward(a);self.assertIs(control.forward(a),original)
        self.assertIs(control.forward(b)[0],b);self.assertEqual(control.calls,2)

    def test_missing_models_fail_before_execution(self):
        with tempfile.TemporaryDirectory() as root:
            with self.assertRaises(FileNotFoundError):
                verified_files(Path(root).resolve())

    def test_stage_reports_failure_and_deadline_terminates_child(self):
        with tempfile.TemporaryDirectory() as root:
            output = Path(root)
            command = [sys.executable, '-c', 'import json; print(json.dumps({"error":"controlled failure"}),flush=True); raise SystemExit(1)']
            with self.assertRaisesRegex(RuntimeError, 'controlled failure'):
                run_stage(command, output, 'failure', time.monotonic()+5)
            started = time.monotonic()
            with self.assertRaises(TimeoutError):
                run_stage([sys.executable, '-c', 'import time; time.sleep(30)'], output, 'timeout', time.monotonic()+.1)
            self.assertLess(time.monotonic()-started, 3)


if __name__ == '__main__':
    unittest.main()
