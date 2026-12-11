"""Refusal boundaries for the frozen upstream model preparation entrypoint."""
from pathlib import Path
import sys
import tempfile
import unittest

ROOT=Path(__file__).resolve().parents[2]
sys.path.insert(0,str(ROOT/'native/language'))
from prepare_opus import prepare


class PreparationRefusals(unittest.TestCase):
    def test_unenrolled_archive_never_creates_model_output(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);archive=root/'source.zip';archive.write_bytes(b'untrusted')
            output=root/'converted'
            with self.assertRaisesRegex(ValueError,'enrolled upstream'):
                prepare(archive,output)
            self.assertFalse(output.exists())

    def test_symlink_source_is_refused_and_existing_output_preserved(self):
        with tempfile.TemporaryDirectory() as folder:
            root=Path(folder);original=root/'original';original.write_bytes(b'preserve')
            archive=root/'source.zip';archive.symlink_to(original)
            output=root/'converted';output.mkdir();(output/'existing').write_bytes(b'user-data')
            with self.assertRaisesRegex(ValueError,'regular downloaded'):
                prepare(archive,output)
            self.assertEqual(original.read_bytes(),b'preserve')
            self.assertEqual((output/'existing').read_bytes(),b'user-data')


if __name__=='__main__':unittest.main()
