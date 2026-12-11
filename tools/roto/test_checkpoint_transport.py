#!/usr/bin/env python3
"""Independent binary-checkpoint parser tests without loading ML dependencies."""
import ast
import hashlib
import os
from pathlib import Path
import struct
import tempfile
import unittest

SOURCE = Path(__file__).resolve().parents[2] / "native/roto/worker.py"
module = ast.parse(SOURCE.read_text())
names = {"_read_exact_fd", "_receive_checkpoint"}
namespace = dict(os=os, struct=struct, hashlib=hashlib)
exec(compile(ast.Module(body=[node for node in module.body if isinstance(node, ast.FunctionDef) and node.name in names], type_ignores=[]), str(SOURCE), "exec"), namespace)


class CheckpointTransport(unittest.TestCase):
    def receive(self, packet, *, digest=None):
        with tempfile.TemporaryDirectory() as folder:
            destination = Path(folder) / "checkpoint.pt"
            read_fd, write_fd = os.pipe()
            try:
                os.write(write_fd, packet)
                os.close(write_fd)
                write_fd = None
                result = namespace["_receive_checkpoint"](read_fd, destination, 4, digest or hashlib.sha256(b"good").hexdigest())
                self.assertEqual(result, destination)
                self.assertEqual(destination.read_bytes(), b"good")
            finally:
                os.close(read_fd)
                if write_fd is not None:
                    os.close(write_fd)

    def test_valid_checkpoint_is_materialized_only_as_private_file(self):
        self.receive(struct.pack(">Q", 4) + b"good")

    def test_size_is_refused_before_reading_body(self):
        for size in (0, 3, 5, 2**64 - 1):
            with self.subTest(size=size), self.assertRaisesRegex(ValueError, "size differs"):
                self.receive(struct.pack(">Q", size))

    def test_corrupt_checkpoint_is_refused(self):
        with self.assertRaisesRegex(ValueError, "checksum differs"):
            self.receive(struct.pack(">Q", 4) + b"evil")

    def test_truncated_header_and_body_fail_closed(self):
        for packet in (b"", b"123", struct.pack(">Q", 4) + b"go"):
            with self.subTest(packet=packet), self.assertRaises(EOFError):
                self.receive(packet)


if __name__ == "__main__":
    unittest.main()
