"""Default worker build entrypoint for the source-validated GPU candidate."""
from pathlib import Path
import runpy
import sys

builder = Path(__file__).resolve().with_name("build_gpu_runtime.py")
sys.argv[0] = str(builder)
runpy.run_path(str(builder), run_name="__main__")
