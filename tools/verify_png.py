"""Independent stdlib PNG decoder and hand-authored expected values for AFS-001.
No production renderer, transfer function or Rust PNG decoder is used.
Only the explicitly exported noninterlaced RGBA8 PNG subset is accepted.
"""
import json
import struct
import zlib
from pathlib import Path

B = [0, 0, 255, 255]
R = [255, 0, 0, 255]
P = [188, 0, 188, 255]
M = [225, 0, 137, 255]
EXPECTED = {0: [P, P, B, B], 6: [B, M, M, B], 12: [B, B, R, R], 23: [B, B, R, R]}

def decode(path):
    raw = path.read_bytes()
    assert raw[:8] == b'\x89PNG\r\n\x1a\n'
    at, compressed, chunks = 8, bytearray(), []
    width = height = None
    while at < len(raw):
        length = struct.unpack('>I', raw[at:at+4])[0]
        kind = raw[at+4:at+8]
        data = raw[at+8:at+8+length]
        crc = struct.unpack('>I', raw[at+8+length:at+12+length])[0]
        assert zlib.crc32(kind + data) & 0xffffffff == crc
        chunks.append(kind.decode('ascii'))
        if kind == b'IHDR':
            width, height, depth, color, method, filtering, interlace = struct.unpack('>IIBBBBB', data)
            assert (depth, color, method, filtering, interlace) == (8, 6, 0, 0, 0)
        elif kind == b'IDAT':
            compressed.extend(data)
        elif kind == b'sRGB':
            assert data == b'\x01'  # Relative colorimetric intent.
        at += length + 12
        if kind == b'IEND':
            break
    assert at == len(raw) and chunks.count('sRGB') == 1 and chunks[-1] == 'IEND'
    assert not {'iCCP', 'gAMA', 'cHRM'} & set(chunks), 'conflicting profile chunks'
    data = zlib.decompress(bytes(compressed))
    stride = width * 4
    assert len(data) == height * (stride + 1)
    previous = bytearray(stride)
    rows = []
    def paeth(a, b, c):
        p = a + b - c
        distances = [abs(p-a), abs(p-b), abs(p-c)]
        return [a, b, c][distances.index(min(distances))]
    for y in range(height):
        start = y * (stride+1)
        mode = data[start]
        assert mode in range(5)
        row = bytearray(data[start+1:start+1+stride])
        for i in range(stride):
            left = row[i-4] if i >= 4 else 0
            up = previous[i]
            upper_left = previous[i-4] if i >= 4 else 0
            prediction = [0, left, up, (left+up)//2, paeth(left, up, upper_left)][mode]
            row[i] = (row[i] + prediction) % 256
        rows.append([list(row[i:i+4]) for i in range(0, stride, 4)])
        previous = row
    return {'width': width, 'height': height, 'chunks': chunks, 'rows': rows}

def verify(directory):
    comparisons = []
    for frame, expected in EXPECTED.items():
        decoded = decode(directory / f'frame-{frame:04}.png')
        assert (decoded['width'], decoded['height']) == (4, 2)
        assert decoded['rows'] == [expected, expected], (frame, decoded['rows'])
        comparisons.append({'frame': frame, 'status': 'pass', 'expected_rows': [expected, expected], 'actual': decoded})
    return comparisons

if __name__ == '__main__':
    print(json.dumps(verify(Path(__file__).resolve().parents[1] / 'out/frames'), indent=2))
