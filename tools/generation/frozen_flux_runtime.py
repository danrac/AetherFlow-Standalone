"""Fixed FLUX adapter entry point; deliberately not a general Python launcher."""
from pathlib import Path
import hashlib
import multiprocessing
import os
import runpy
import sys

os.environ.update(HF_HUB_OFFLINE="1", TRANSFORMERS_OFFLINE="1", HF_HUB_DISABLE_TELEMETRY="1", TOKENIZERS_PARALLELISM="false")
multiprocessing.freeze_support()
arguments = list(sys.argv[1:])
if arguments[:2] != ["-I", "-B"] or len(arguments) < 4:
    raise SystemExit("This runtime accepts only the fixed offline AetherFlow FLUX adapter")
requested = Path(arguments[2])
source = Path(sys._MEIPASS) / "sources/flux_node_worker.py"
if requested.name != source.name or requested.is_symlink() or hashlib.sha256(requested.read_bytes()).digest() != hashlib.sha256(source.read_bytes()).digest():
    raise SystemExit("FLUX adapter differs from the frozen runtime enrollment")
operation = arguments[3:]
if not ((len(operation) == 2 and operation[0] in ("--verify-model", "--verify-runtime")) or (len(operation) == 3 and operation[0] == "--node-request")):
    raise SystemExit("Unsupported frozen FLUX operation")
sys.argv = [str(source), *operation]
sys.path.insert(0, str(source.parent))
runpy.run_path(str(source), run_name="__main__")
