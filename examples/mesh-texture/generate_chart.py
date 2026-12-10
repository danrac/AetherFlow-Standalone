"""Deterministic 2x2 RGBA chart: red/green above blue/white. No external assets."""
from pathlib import Path
import struct
import zlib

def chunk(tag, data):
    return struct.pack('>I', len(data)) + tag + data + struct.pack('>I', zlib.crc32(tag + data) & 0xffffffff)

raw = b'\0' + bytes([255, 0, 0, 255, 0, 255, 0, 255]) + b'\0' + bytes([0, 0, 255, 255, 255, 255, 255, 255])
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 2, 2, 8, 6, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(raw)) + chunk(b'IEND', b'')
Path(__file__).with_name('chart.png').write_bytes(png)
