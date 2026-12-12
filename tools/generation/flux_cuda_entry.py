"""Frozen entry point: fixed worker only, never arbitrary Python scripts."""
import multiprocessing
import sys

sys.dont_write_bytecode = True
multiprocessing.freeze_support()
from flux_cuda_worker import main

if __name__ == "__main__":
    raise SystemExit(main())
