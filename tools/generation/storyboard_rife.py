"""Offline RIFE Metal adapter for an explicitly bounded storyboard gap."""
from io import BytesIO
from pathlib import Path
import struct
import subprocess

from PIL import Image

from lineart_pilot import ROOT, decode_png, hash_file, read_file

RIFE = ROOT / "models/rife-metal-0.1.8"
FILES = {
    "bin/rife-metal": "3eb43a3596b7da78f0b73895fcc2c84ee8d244c9225e98872f811cb7a2428ed2",
    "share/rife-metal/rife-v4.25.rmw": "ef29a643a76a9202600458a23dddce16919337ef01743d0fbe817684ec990f74",
    "bin/RifeMetal_RifeMetalCore.bundle/BackwardWarp.air": "1dfb826d5ebeee0f4f46f5b17d5100059585c46ee3c60ba973d5ba7c2f7db5ec",
    "bin/RifeMetal_RifeMetalCore.bundle/default.metallib": "eea398a2bd3f1b66a3b3dc0c76429dd48b26cc69b47d9bebae9272ae27942d8c",
}


def verify_runtime():
    for name, expected in FILES.items():
        path = RIFE / name
        if path.resolve(strict=True) != path or not path.is_file() or hash_file(path) != expected:
            raise ValueError(f"RIFE file differs from its verified release: {name}")
    return FILES["share/rife-metal/rife-v4.25.rmw"]


def normalize_png(path):
    # ImageIO adds identity EXIF when it encodes the GPU output. Retain the
    # encoded pixels and sRGB declaration and discard only that metadata.
    raw = read_file(path)
    with Image.open(BytesIO(raw)) as image:
        if image.getexif().get(274, 1) != 1:
            raise ValueError("RIFE returned an unexpected PNG orientation")
    cleaned = bytearray(raw[:8])
    offset = 8
    while offset < len(raw):
        size, kind = struct.unpack_from(">I4s", raw, offset)
        end = offset + size + 12
        if end > len(raw):
            raise ValueError("RIFE returned an incomplete PNG")
        if kind != b"eXIf":
            cleaned.extend(raw[offset:end])
        offset = end
    decoded = decode_png(cleaned)
    if decoded.size != (480,640) or decoded.getchannel("A").getextrema() != (255,255):
        raise ValueError("RIFE returned a frame with the wrong extent or alpha")
    path.write_bytes(cleaned)


def interpolate(left: Path, right: Path, intervals: int, scratch: Path):
    if not 2 <= intervals <= 24:
        raise ValueError("Add a key pose so each RIFE gap spans at most 24 intervals")
    points = [i / intervals for i in range(1, intervals)]
    exact = scratch / "frame.png"
    command = [
        "/usr/bin/sandbox-exec", "-p", "(version 1) (allow default) (deny network*)",
        str(RIFE / "bin/rife-metal"), "-0", str(left), "-1", str(right), "-o", str(exact),
        "-m", str(RIFE / "share/rife-metal/rife-v4.25.rmw"), "--tier", "hq",
        "--timesteps", ",".join(format(point,".12g") for point in points),
    ]
    worker = subprocess.run(command, capture_output=True, timeout=60, check=False)
    if worker.returncode:
        raise ValueError(f"Offline RIFE failed: {worker.stderr[-1500:].decode(errors='replace')}")
    if len(points) == 1:
        outputs = [exact]
    else:
        outputs = sorted(scratch.glob("frame_t*.png"), key=lambda path: float(path.stem[7:]))
        times = [float(path.stem[7:]) for path in outputs]
        # RIFE's filename format rounds to four decimal places, while the
        # inference invocation receives each fraction at full CLI precision.
        if len(times) != len(points) or any(abs(a-b)>0.000051 for a,b in zip(times,points)):
            raise ValueError("RIFE returned a different set of frame times")
    for image in outputs:
        normalize_png(image)
    return outputs
