"""Admission and authenticated-package contracts; no model execution required."""
import copy, hashlib, json, tempfile, unittest, zipfile
from pathlib import Path
import wan_fastmetal_worker as w
class Contract(unittest.TestCase):
    def request(self):
        return dict(prompt='A red sailboat',seed=42,width=832,height=480,video=dict(frames=9,fps=12))
    def test_caps_and_discrete_lengths(self):
        for (width,height),cap in w.SHAPES.items():
            r=self.request();r.update(width=width,height=height)
            for fps in [12,24]:
                for frames in range(9,cap+1,4):
                    r['video']=dict(frames=frames,fps=fps);w.validate_request(r)
            r['video']['frames']=cap+4
            with self.assertRaises(ValueError):w.validate_request(r)
    def test_custom_dimensions_and_clip_limits(self):
        for width,height,cap in [(128,128,65),(512,192,65),(512,448,49),(480,832,33),(800,480,33)]:
            r=self.request();r.update(width=width,height=height);r['video']['frames']=cap;w.validate_request(r)
            r['video']['frames']=cap+4
            with self.assertRaises(ValueError):w.validate_request(r)
        for width,height in [(112,512),(864,128),(832,512),(512,496),(True,128),(512.0,128),(2**40,128)]:
            r=self.request();r.update(width=width,height=height)
            with self.subTest(width=width,height=height),self.assertRaises(ValueError):w.validate_request(r)
    def test_refuses_incompatible_recipes_without_modifying(self):
        variants=[dict(width=640,height=368),dict(width=416,height=240),dict(seed=True),dict(seed=-1),dict(seed=2**32),dict(prompt=' '),dict(prompt='x'*4097),dict(video=dict(frames=10,fps=12)),dict(video=dict(frames=9,fps=30)),dict(extra=1)]
        for changes in variants:
            r=self.request();r.update(changes);before=copy.deepcopy(r)
            with self.assertRaises((ValueError,TypeError)):w.validate_request(r)
            self.assertEqual(r,before)
    def test_dependency_corruption_and_redirection(self):
        with tempfile.TemporaryDirectory() as d:
            root=Path(d).resolve();file=root/'dependency';file.write_bytes(b'good')
            oldpins,oldsizes=w.PINS,w.FILE_SIZES
            try:
                w.PINS={'dependency':hashlib.sha256(b'good').hexdigest()};w.FILE_SIZES={'dependency':4}
                self.assertEqual(w.verified_file(root,'dependency'),file)
                file.write_bytes(b'evil')
                with self.assertRaises(ValueError):w.verified_file(root,'dependency')
                file.unlink();other=root/'other';other.write_bytes(b'good');file.symlink_to(other)
                with self.assertRaises(ValueError):w.verified_file(root,'dependency')
            finally:w.PINS,w.FILE_SIZES=oldpins,oldsizes
    def test_vendor_archive_matches_reviewable_sources_and_pin(self):
        root=Path(__file__).resolve().parent;archive=root/'wan_fastmetal_core.zip'
        self.assertEqual(w.digest(archive),w.CORE_SHA256)
        with zipfile.ZipFile(archive) as z:
            expected={str(p.relative_to(root)) for p in (root/'wan_fastmetal_core').iterdir() if p.is_file()}
            self.assertEqual(set(z.namelist()),expected)
            for name in z.namelist():self.assertEqual(z.read(name),(root/name).read_bytes())
            source=json.loads(z.read('wan_fastmetal_core/SOURCE.json'))
            self.assertEqual(source['commit'],'4c41c999980f4597d768342d5be3dd7dcd5d25b9')
            self.assertIn(b'Apache License',z.read('wan_fastmetal_core/LICENSE'))
    def test_image_reference_is_bounded_authenticated_and_local(self):
        import struct
        with tempfile.TemporaryDirectory() as d:
            root=Path(d).resolve();p=root/'starting-image.png';data=b'\x89PNG\r\n\x1a\n'+struct.pack('>I',13)+b'IHDR'+struct.pack('>II',832,480)+bytes(20);p.write_bytes(data)
            r=self.request();r['image']={'file':p.name,'sha256':hashlib.sha256(data).hexdigest()};w.validate_request(r);self.assertEqual(w.image_payload(root,r),data)
            r['image']['file']='../elsewhere.png'
            with self.assertRaises(ValueError):w.validate_request(r)
            r['image']['file']=p.name;p.write_bytes(data+b'x')
            with self.assertRaises(ValueError):w.image_payload(root,r)
            p.unlink();other=root/'other.png';other.write_bytes(data);p.symlink_to(other)
            with self.assertRaises(ValueError):w.image_payload(root,r)

if __name__=='__main__':unittest.main()
