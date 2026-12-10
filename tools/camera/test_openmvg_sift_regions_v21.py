#!/usr/bin/env python3
"""Prove the pinned OpenMVG 2.1 SIFT Regions file bridge in an isolated fixture.

OpenMVG source identity: v2.1, commit
01193a245ee3c36458e650b1cf4402caad8983ef (MPL-2.0).
The fixture writes SIOPointFeature text rows and native 64-bit little-endian
SIFT_Regions byte descriptors, then asks the shipped OpenMVG matcher to load
and match them using the pinned RootSIFT metadata. It does not extract image
features or run a production camera solve.
"""

from __future__ import annotations

import json
import shutil
import struct
import subprocess
import tempfile
from pathlib import Path


ROOT = Path(__file__).resolve().parents[2]
SOURCE = ROOT / ".tooling/openMVG-v2.1"
RUNTIME = ROOT / ".tooling/openmvg-runtime-v2.1/bin"
EXPECTED_COMMIT = "01193a245ee3c36458e650b1cf4402caad8983ef"
SENSOR_DB = ROOT / ".tooling/openmvg-runtime-v2.1/share/openMVG/sensor_width_camera_database.txt"
DESCRIBER_FIXTURE = ROOT / "out/camera-solve-img7330/matches/image_describer.json"
IMAGE_FIXTURES = [ROOT / "examples/media/Gradient.png", ROOT / "examples/roto/astronaut.png"]


def run(argv: list[str]) -> subprocess.CompletedProcess[str]:
    result = subprocess.run(argv, capture_output=True, text=True, check=False)
    if result.returncode:
        raise RuntimeError(
            f"command failed ({result.returncode}): {' '.join(argv)}\n"
            f"stdout:\n{result.stdout}\nstderr:\n{result.stderr}"
        )
    return result


def rootsift_fixture_descriptor(group: int) -> bytes:
    """Build quantized SIFT_Regions bytes using the v2.1 RootSIFT formula."""
    histogram = [0.0] * 128
    start = group * 16
    for index in range(start, start + 8):
        histogram[index] = 1.0
    total = sum(histogram) + 1.1920928955078125e-7  # float epsilon in the pinned implementation
    return bytes(int(512.0 * (value / total) ** 0.5) for value in histogram)


def write_regions(folder: Path, basename: str) -> list[bytes]:
    descriptors = [rootsift_fixture_descriptor(index) for index in range(4)]
    with (folder / f"{basename}.feat").open("w", encoding="ascii", newline="\n") as stream:
        for index in range(4):
            stream.write(f"{24 + index * 32}.0 {28 + index * 24}.0 1.0 0.0\n")
    with (folder / f"{basename}.desc").open("wb") as stream:
        stream.write(struct.pack("<Q", len(descriptors)))
        stream.writelines(descriptors)
    return descriptors


def read_descriptors(path: Path) -> list[bytes]:
    payload = path.read_bytes()
    if len(payload) < 8:
        raise AssertionError("descriptor file is shorter than the v2.1 count header")
    count = struct.unpack("<Q", payload[:8])[0]
    expected_size = 8 + count * 128
    if len(payload) != expected_size:
        raise AssertionError(f"descriptor file size {len(payload)} != {expected_size}")
    return [payload[8 + index * 128 : 8 + (index + 1) * 128] for index in range(count)]


def main() -> None:
    commit = run(["git", "-C", str(SOURCE), "rev-parse", "HEAD"]).stdout.strip()
    if commit != EXPECTED_COMMIT:
        raise AssertionError(f"OpenMVG source revision changed: {commit}")
    if not (RUNTIME / "openMVG_main_ComputeMatches").is_file():
        raise AssertionError("pinned OpenMVG ComputeMatches executable is missing")
    if not SENSOR_DB.is_file() or not DESCRIBER_FIXTURE.is_file():
        raise AssertionError("version-pinned runtime metadata fixture is missing")
    metadata = json.loads(DESCRIBER_FIXTURE.read_text(encoding="utf-8"))
    describer = metadata["image_describer"]
    assert describer["polymorphic_name"] == "SIFT_Image_describer"
    assert describer["ptr_wrapper"]["data"]["params"]["root_sift"] is True
    assert metadata["regions_type"]["polymorphic_name"] == "SIFT_Regions"

    with tempfile.TemporaryDirectory(prefix="afs-openmvg-sift-regions-v21-") as temporary:
        work = Path(temporary)
        images = work / "images"
        matches = work / "matches"
        images.mkdir()
        matches.mkdir()
        for index, fixture in enumerate(IMAGE_FIXTURES):
            if not fixture.is_file():
                raise AssertionError(f"fixture image missing: {fixture}")
            shutil.copyfile(fixture, images / f"frame_{index:02}.png")

        run(
            [
                str(RUNTIME / "openMVG_main_SfMInit_ImageListing"),
                "-i",
                str(images),
                "-o",
                str(matches),
                "-d",
                str(SENSOR_DB),
                "-f",
                "1000",
                "-c",
                "1",
            ]
        )
        (matches / "image_describer.json").write_text(
            DESCRIBER_FIXTURE.read_text(encoding="utf-8"), encoding="utf-8"
        )
        sfm = json.loads((matches / "sfm_data.json").read_text(encoding="utf-8"))
        view_names = [
            Path(view["value"]["ptr_wrapper"]["data"]["filename"]).stem
            for view in sfm["views"]
        ]
        if len(view_names) != 2:
            raise AssertionError(f"expected two generated views, got {view_names}")
        expected = [write_regions(matches, name) for name in view_names]
        for name, descriptors in zip(view_names, expected, strict=True):
            actual = read_descriptors(matches / f"{name}.desc")
            if actual != descriptors:
                raise AssertionError(f"serialized RootSIFT bytes failed round trip for {name}")

        output_matches = matches / "matches.putative.bin"
        result = run(
            [
                str(RUNTIME / "openMVG_main_ComputeMatches"),
                "-i",
                str(matches / "sfm_data.json"),
                "-o",
                str(output_matches),
                "-n",
                "BRUTEFORCEL2",
                "-r",
                "0.8",
                "-f",
                "1",
            ]
        )
        if not output_matches.is_file() or output_matches.stat().st_size <= 9:
            raise AssertionError("OpenMVG did not emit a match result from the fixture Regions")
        if "Running matching on #pairs: 1" not in result.stdout + result.stderr:
            raise AssertionError("OpenMVG did not execute the expected one-pair fixture")
        print(
            json.dumps(
                {
                    "status": "passed",
                    "openmvg_tag": "v2.1",
                    "openmvg_commit": commit,
                    "license": "MPL-2.0",
                    "region_type": "SIFT_Regions",
                    "descriptor_type": "uint8[128]",
                    "root_sift": True,
                    "fixture_views": view_names,
                    "descriptor_roundtrip": "4 descriptors per view; 128 bytes each",
                    "runtime_matcher": "BRUTEFORCEL2 ratio=0.8",
                    "production_feature_extraction_tested": False,
                },
                indent=2,
            )
        )


if __name__ == "__main__":
    main()
