"""Interpret a storyboard prompt via an isolated, temporary local Ollama runner."""
import http.client
import json
import os
from pathlib import Path
import signal
import select
import socket
import subprocess
import sys
import tempfile
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

MIN_AVAILABLE_MEMORY = 9 * 2**30
MODEL = "qwen2.5-coder:7b"
OLLAMA = "/opt/homebrew/bin/ollama"
QWEN35_OLLAMA = "/Applications/Ollama.app/Contents/Resources/ollama"
MISTRAL_PACKAGE_BYTES = 15_177_384_862
MISTRAL_MIN_AVAILABLE_MEMORY = MISTRAL_PACKAGE_BYTES + 2 * 2**30
MISTRAL_PROFILES = ("mistral-creative", "mistral-vision")
# Host-enrolled bounded candidate profiles; the model cannot select these policies.
CANDIDATE_PROFILES = {
    "qwen3-candidate": ("qwen3-coder:30b", "qwen3-coder/30b", 18_556_700_761),
    "gemma4-26b-creative": ("gemma4:26b", "gemma4/26b", 18_731_025_629),
    "gemma4-12b-creative": ("gemma4:12b", "gemma4/12b", 8_021_618_941),
    "gemma4-26b-qat-cold": ("gemma4:26b-a4b-it-qat", "gemma4/26b-a4b-it-qat", 15_634_200_848),
    "qwen38-creative": ("qwen3.8:27b", "qwen3.8/27b", 17_741_872_154),
}
GUARDED_PROFILES = (*MISTRAL_PROFILES, *CANDIDATE_PROFILES)
CANDIDATE_LIMITS={"qwen3-candidate":(12288,4096),"gemma4-26b-creative":(12288,4096),"gemma4-26b-qat-cold":(4096,1024)}

PROFILE = """(version 1)
(allow default)
(deny network*)
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
(allow network-outbound (remote ip "localhost:*"))
"""
PROPERTIES = {
    "action": {"type": "string"},
    "title": {"type": "string"},
    "frames": {"type": "integer"},
    "hold": {"type": "integer"},
    "note": {"type": "string"},
}
SCHEMA = {
    "type": "object", "required": ["shots", "unsupported"], "additionalProperties": False,
    "properties": {
        "shots": {"type": "array", "maxItems": 3, "items": {
            "type": "object", "required": list(PROPERTIES), "additionalProperties": False,
            "properties": PROPERTIES,
        }},
        "unsupported": {"type": "array", "items": {"type": "string"}},
    },
}


def reclaimable_budget(reported_available, free_bytes, file_backed_bytes, model_resident_bytes):
    # Alternative lower-bound accounting, never available + all file cache:
    # inactive file pages already occur in reported_available. Subtract the
    # whole registered model process tree RSS conservatively from file budget.
    return max(reported_available, max(0,free_bytes+file_backed_bytes-model_resident_bytes))


def model_memory_snapshot(model_pid=None):
    import psutil
    import re
    import sys
    vm=psutil.virtual_memory()
    result={"availableBytes":vm.available,"reportedAvailableBytes":vm.available,"modelResidentUpperBoundBytes":0,"swapBytes":psutil.swap_memory().used,"basis":"psutil.available","pressureLevel":1}
    if sys.platform!="darwin":return result
    try:
        raw=subprocess.run(["/usr/bin/vm_stat"],capture_output=True,text=True,check=True,timeout=1).stdout
        page=int(re.search(r"page size of (\d+) bytes",raw)[1])
        free=int(re.search(r"^Pages free:\s+(\d+)",raw,re.M)[1])*page
        backed=int(re.search(r"^File-backed pages:\s+(\d+)",raw,re.M)[1])*page
        pressure=int(subprocess.run(["/usr/sbin/sysctl","-n","kern.memorystatus_vm_pressure_level"],capture_output=True,text=True,check=True,timeout=1).stdout.strip())
        rss=0
        if model_pid is not None:
            root=psutil.Process(model_pid)
            for process in [root,*root.children(recursive=True)]:
                try:rss+=process.memory_info().rss
                except psutil.NoSuchProcess:pass
        result.update(availableBytes=reclaimable_budget(vm.available,free,backed,rss),freeBytes=free,fileBackedBytes=backed,modelResidentUpperBoundBytes=rss,pressureLevel=pressure,basis="max(reported available, free + pageable file-backed - registered model-tree RSS); no cache double count")
    except Exception as exc:
        # Admission remains conservative if platform accounting is unavailable.
        # An in-flight guard cannot silently continue with stale optimistic data.
        if model_pid is not None:raise RuntimeError("Native resource guard: memory accounting failed") from exc
    return result

def wait_for_memory(timeout=0, minimum_available=MIN_AVAILABLE_MEMORY, reclaimable=False):
    """Bounded admission wait for transient teardown pressure; never lower the floor."""
    import psutil
    if not isinstance(timeout, (int, float)) or not 0 <= timeout <= 10:
        raise ValueError("Invalid local Qwen memory-admission timeout")
    deadline = time.monotonic() + timeout
    while (model_memory_snapshot()["availableBytes"] if reclaimable else psutil.virtual_memory().available) < minimum_available:
        if time.monotonic() >= deadline:
            required = str(minimum_available // 2**30) if minimum_available % 2**30 == 0 else f"{minimum_available / 2**30:.2f}"
            raise ValueError(f"Local inference needs {required} GiB available memory" + (" budget" if reclaimable else ""))
        time.sleep(.2)


def guarded_model_response(read, timeout, *, sample_memory=None, model_pid=None):
    """Trusted provider guard. Sampled system headroom, not reserved/peak memory.

    Only the new 24B profiles use this path. No model output can change its
    limits. Exceptions unwind the existing supervised server context.
    """
    import queue
    import threading
    if not isinstance(timeout,(int,float)) or isinstance(timeout,bool) or not 0 < timeout <= 180:
        raise ValueError("Invalid guarded inference deadline")
    latest = {}
    def platform_sample():
        latest.update(model_memory_snapshot(model_pid))
        if latest["pressureLevel"] not in (0,1):
            raise RuntimeError("Native resource guard: macOS memory pressure warning or critical level")
        return latest["availableBytes"],latest["swapBytes"]
    sample_memory = sample_memory or platform_sample
    initial_available, initial_swap = sample_memory()
    minimum_free = 2**30
    max_swap_growth = 256 * 2**20
    if initial_available < minimum_free:
        raise RuntimeError("Native resource guard: insufficient available memory; no model request started")
    stats={"minimumObservedAvailableBytes":initial_available,"maximumObservedSwapGrowthBytes":0,"samples":1,"reserveAvailableBytes":minimum_free,"maximumSwapGrowthBytes":max_swap_growth,"scope":"Sampled whole-system headroom/swap; not unique process/GPU allocation or a global reservation"}
    result=queue.Queue(maxsize=1)
    def worker():
        try:result.put((True,read()))
        except Exception as exc:result.put((False,exc))
    threading.Thread(target=worker,daemon=True).start()
    deadline=time.monotonic()+timeout
    while True:
        remaining=deadline-time.monotonic()
        if remaining<=0:raise TimeoutError("Native resource guard: inference deadline exceeded")
        try:
            ok,value=result.get(timeout=min(.1,remaining))
        except queue.Empty:
            available,swap=sample_memory();growth=max(0,swap-initial_swap)
            stats["samples"]+=1;stats["minimumObservedAvailableBytes"]=min(stats["minimumObservedAvailableBytes"],available)
            stats["maximumObservedSwapGrowthBytes"]=max(stats["maximumObservedSwapGrowthBytes"],growth)
            if available<minimum_free or growth>max_swap_growth:
                raise RuntimeError("Native resource guard: stopped inference for low available memory or excessive swap growth")
            continue
        if not ok:raise value
        if latest:stats["lastMemoryAccounting"]=latest
        return value,stats

def incomplete_response_error(result, *, profile, context, prediction):
    """Preserve bounded provider facts on failure; never parse/execute partial content."""
    fields={key:result.get(key) for key in ("model","done_reason","prompt_eval_count","eval_count","load_duration","prompt_eval_duration","eval_duration")}
    fields.update(profile=profile,contextTokens=context,predictionTokenCeiling=prediction)
    return "INFERENCE_TRUNCATED: incomplete local response; " + json.dumps(fields,separators=(",",":"))


# The existing Rust model lease owns this private runner and all worker jobs.
# No URL, port, PID or launch command is accepted from a model response.
WARM_MODEL = "qwen3.5:9b"
WARM_CONTEXT = 16384
WARM_IDLE_SECONDS = 75


def _owns_socket(pid, port, peer=None, *, timeout=2):
    if not 1 < pid < 2**31 or not 1024 <= port <= 65535:
        return False
    state = "LISTEN" if peer is None else "ESTABLISHED"
    address = f"n127.0.0.1:{port}"
    if peer is not None:
        address += f"->127.0.0.1:{peer}"
    try:
        result = subprocess.run(
            ["/usr/sbin/lsof", "-nP", "-a", "-p", str(pid), f"-iTCP:{port}", f"-sTCP:{state}", "-Fn"],
            capture_output=True, check=True, text=True, timeout=timeout,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return address in result.stdout.splitlines()


def _wait_for_owned_connection(pid, port, peer):
    # TCP connect can finish before the runner's accept() adopts the socket.
    # Retry observation briefly on this same socket only. No request bytes,
    # reconnections, weaker owner tests, or fallback while awaiting ownership.
    deadline = time.monotonic() + .45
    while True:
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return False
        if _owns_socket(pid, port, peer, timeout=min(remaining, .2)):
            return True
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not _owns_socket(pid, port, timeout=min(remaining, .2)):
            return False
        time.sleep(min(.025, max(0.,deadline-time.monotonic())))


MANAGED_GEMMA_PROFILE="gemma4-12b-creative"
MANAGED_QAT_PROFILE="gemma4-26b-qat-cold"
MANAGED_QWEN_MANIFEST="56671c2ab9385f9cfcb404638e32cd62d88e3501d44822208363c010179a3c90"
MANAGED_GEMMA_MANIFEST="6114515d63c17436a7c0417d82820ac65ad643e2806c5a3c89cb62846436ed0b"
MANAGED_QAT_MANIFEST="2dd70431afed94dd3688d790443768c1487ed086b57147ff083851116ae4c4e4"
MANAGED_COLD_GEMMA = {
    MANAGED_GEMMA_PROFILE: MANAGED_GEMMA_MANIFEST,
    MANAGED_QAT_PROFILE: MANAGED_QAT_MANIFEST,
}
# Separate enrollee; never interpreted as a Qwen warm lease. A future signed
# caller must supply its own authenticated profile/manifest/asset proof.
def _managed_gemma_binding(raw,profile,manifest,owns_socket=None):
    if profile not in MANAGED_COLD_GEMMA or manifest!=MANAGED_COLD_GEMMA[profile]:
        raise RuntimeError("Unqualified isolated model profile")
    parts=raw.split(":")
    if len(parts)!=2 or any(not x.isascii() or not x.isdigit() or len(x)>10 for x in parts):
        raise RuntimeError("Invalid supervised local runner binding")
    pid,port=map(int,parts)
    owns_socket=owns_socket or _owns_socket
    if pid<=1 or not 1024<=port<=65535 or not owns_socket(pid,port):
        raise RuntimeError("The supervised local runner no longer owns its listener")
    return pid,port


# Explicitly enrolled debug-only Gemma worker lease. The app never takes
# an address from a prompt and cannot fall back to another local server.
GEMMA_WARM_SECONDS = 900
GEMMA_WARM_LEASE = "gemma-warm-test-v1.json"


def _gemma_warm_requested():
    return os.environ.get("AETHERFLOW_GEMMA_WARM_TEST") == "1"


def _warm_lease_path(store):
    return Path(store) / GEMMA_WARM_LEASE


def _pid_executable(pid):
    import ctypes
    lib = ctypes.CDLL("/usr/lib/libproc.dylib")
    read_path = lib.proc_pidpath
    read_path.argtypes = [ctypes.c_int, ctypes.c_void_p, ctypes.c_uint32]
    read_path.restype = ctypes.c_int
    buf = ctypes.create_string_buffer(4096)
    if read_path(pid, buf, len(buf)) <= 0:
        raise RuntimeError("The warm Gemma process is not available")
    return Path(os.fsdecode(buf.value)).resolve(strict=True)


def _warm_test_binding(store, runner):
    import hashlib, stat
    lease = _warm_lease_path(store)
    with os.fdopen(os.open(lease, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
        meta = os.fstat(stream.fileno())
        if not stat.S_ISREG(meta.st_mode) or meta.st_uid != os.getuid() or meta.st_mode & 0o077 or not 0 < meta.st_size < 4096:
            raise RuntimeError("Invalid private warm Gemma lease")
        data = json.loads(stream.read(4096))
    if (not isinstance(data, dict) or set(data) != {"version","pid","port","runner","expires","manifest"}
        or data["version"] != 1 or data["manifest"] != MANAGED_COLD_GEMMA[MANAGED_QAT_PROFILE]
        or type(data["expires"]) is not int or not 0 < data["expires"]-int(time.time()) <= GEMMA_WARM_SECONDS
        or type(data["pid"]) is not int or type(data["port"]) is not int):
        raise RuntimeError("The private warm Gemma lease is invalid or expired")
    binding = _managed_gemma_binding(f'{data["pid"]}:{data["port"]}', MANAGED_QAT_PROFILE, data["manifest"])
    executable = _pid_executable(binding[0])
    if str(executable) != data["runner"]:
        raise RuntimeError("Warm Gemma process executable differs")
    def digest(path):
        with open(path, "rb") as handle:
            return hashlib.file_digest(handle, "sha256").digest()
    if digest(executable) != digest(runner):
        raise RuntimeError("Warm Gemma is not the enrolled bundled runtime")
    return binding


def _warm_gemma_resident(binding):
    models = _managed_json(binding, "/api/ps", limit=32768).get("models")
    return (isinstance(models,list) and len(models)==1 and isinstance(models[0],dict)
            and models[0].get("name")==CANDIDATE_PROFILES[MANAGED_QAT_PROFILE][0]
            and models[0].get("context_length")==4096)


def _warm_gemma_admission(binding):
    return qat_admission(2 * 2**30) if _warm_gemma_resident(binding) else None


def _managed_cold_manifest(store,profile):
    import hashlib
    if profile != "qwen35-creative" and profile not in MANAGED_COLD_GEMMA:
        raise RuntimeError("Unqualified cold profile")
    tag = CANDIDATE_PROFILES[profile][1] if profile in MANAGED_COLD_GEMMA else "qwen3.5/9b"
    relative=Path("models/ollama-library/manifests/registry.ollama.ai/library")/tag
    target=store/relative
    if target.resolve()!=target or not target.is_file() or target.stat().st_size>16384:
        raise RuntimeError("The enrolled isolated model manifest is unavailable")
    if hashlib.sha256(target.read_bytes()).hexdigest()!=MANAGED_COLD_GEMMA.get(profile,MANAGED_QWEN_MANIFEST):
        raise RuntimeError("The enrolled isolated model manifest differed")
    return True


def _supervised_gemma_request(binding,endpoint,request,timeout,model,context,reader=None,guard=None,profile=MANAGED_GEMMA_PROFILE):
    if profile not in MANAGED_COLD_GEMMA or model!=CANDIDATE_PROFILES[profile][0] or request.get("model")!=model:
        raise RuntimeError("Unqualified isolated model profile")
    reader=reader or _managed_json
    guard=guard or guarded_model_response
    result,receipt=guard(lambda: reader(binding,endpoint,data=json.dumps(request).encode(),timeout=timeout),
                         timeout,model_pid=binding[0])
    if not isinstance(result,dict) or result.get("model")!=model:
        raise RuntimeError("The supervised local runner returned a different model")
    return result,{"resourceGuard":receipt,"profile":profile,
                  "requestedContextTokens":context,"residentReuse":False}


def _cold_binding(profile):
    raw=os.environ.get("AETHERFLOW_CREATIVE_COLD_BINDING")
    if _gemma_warm_requested():
        if raw != "private-warm-lease" or profile != MANAGED_QAT_PROFILE or os.environ.get("AETHERFLOW_CREATIVE_COLD_MANIFEST") != MANAGED_COLD_GEMMA[profile]:
            raise RuntimeError("Gemma warm testing requires the isolated QAT enrollment")
        return _warm_test_binding(Path(sys.argv[1]), Path(os.environ["AETHERFLOW_CREATIVE_OLLAMA"]))
    if not raw:
        return None
    if os.environ.get("AETHERFLOW_CREATIVE_WARM_RUNNER"):
        raise RuntimeError("Conflicting supervised runner bindings")
    manifest=os.environ.get("AETHERFLOW_CREATIVE_COLD_MANIFEST")
    if profile in MANAGED_COLD_GEMMA:
        return _managed_gemma_binding(raw,profile,manifest)
    if profile!="qwen35-creative" or manifest!=MANAGED_QWEN_MANIFEST:
        raise RuntimeError("Unqualified isolated model profile")
    items=raw.split(":")
    if len(items)!=2 or any(not s.isascii() or not s.isdigit() or len(s)>10 for s in items):
        raise RuntimeError("Invalid supervised local runner binding")
    pid,port=map(int,items)
    if pid<=1 or not 1024<=port<=65535 or not _owns_socket(pid,port):
        raise RuntimeError("The supervised local runner no longer owns its listener")
    return pid,port


def _managed_runner(profile):
    cold=_cold_binding(profile)
    if cold is not None:return cold
    if os.environ.get("AETHERFLOW_CREATIVE_ISOLATED_GEMMA_RUNNER"):
        raise RuntimeError("Isolated Gemma CLI enrollment not commissioned")
    raw = os.environ.get("AETHERFLOW_CREATIVE_WARM_RUNNER")
    if not raw:
        return None
    if profile not in ("qwen35-creative", "qwen35-vision"):
        raise RuntimeError("The supervised runner is enrolled for Qwen 3.5 9B only")
    parts = raw.split(":")
    if len(parts) != 2 or any(not part.isascii() or not part.isdigit() or len(part) > 10 for part in parts):
        raise RuntimeError("Invalid supervised local runner binding")
    pid, port = map(int, parts)
    if not _owns_socket(pid, port):
        raise RuntimeError("The supervised local runner no longer owns its listener")
    return pid, port


def _managed_json(binding, path, *, data=None, timeout=2, limit=512 * 1024):
    pid, port = binding
    # Verify the server owns this exact accepted connection, not just the
    # advertised port. A closed socket errors; there is no redirect/retry.
    with_socket = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    try:
        with_socket.connect()
        peer = with_socket.sock.getsockname()[1]
        if not _wait_for_owned_connection(pid, port, peer):
            raise RuntimeError("The supervised local runner did not own the connected socket")
        with_socket.request("GET" if data is None else "POST", path, body=data,
                            headers={"Content-Type": "application/json", "Connection": "close"})
        with with_socket.getresponse() as response:
            if response.status != 200:
                # Preserve only a bounded HTTP status category, never the
                # response body, model settings, prompt or server details.
                status=response.status
                category={400:"bad_request",404:"not_found",409:"conflict",422:"unprocessable",429:"busy",500:"internal_error",503:"unavailable"}.get(status,"other")
                raise RuntimeError(f"AF_SUPERVISED_HTTP: {category}")
            raw = response.read(limit + 1)
            if len(raw) > limit:
                raise RuntimeError("The supervised local response exceeds its byte budget")
            return json.loads(raw)
    finally:
        with_socket.close()


def _resident_model(binding):
    value = _managed_json(binding, "/api/ps", limit=32768)
    models = value.get("models")
    return (
        isinstance(models, list) and len(models) == 1
        and models[0].get("name") == WARM_MODEL
        and models[0].get("context_length") == WARM_CONTEXT
    )


def owned_resident_model(profile):
    """Cold admission may be skipped only for the verified, already-loaded slot."""
    binding = _managed_runner(profile)
    if _gemma_warm_requested() and profile == MANAGED_QAT_PROFILE and binding is not None:
        return _warm_gemma_admission(binding) is not None
    if os.environ.get("AETHERFLOW_CREATIVE_COLD_BINDING") or profile in MANAGED_COLD_GEMMA or binding is None or not _resident_model(binding):
        return False
    _check_warm_memory(binding)
    return True


def _check_warm_memory(binding):
    if model_memory_snapshot(binding[0])["pressureLevel"] not in (0, 1):
        raise RuntimeError("The resident local model is under elevated memory pressure")
    wait_for_memory(0, minimum_available=2 * 2**30)


def _wait_for_runner_enrollment(server, port, control_fd, deadline):
    """Prove the spawned server actually accepts the exact loopback peer."""
    def remaining():
        return max(0., deadline - time.monotonic())

    def stop_or_wait(delay):
        return bool(select.select([control_fd], [], [], min(delay, remaining()))[0])

    while remaining() > 0 and server.poll() is None:
        if stop_or_wait(0):
            return False
        if _owns_socket(server.pid, port, timeout=min(.25, remaining())):
            break
        if stop_or_wait(.05):
            return False
    else:
        raise RuntimeError("The private Ollama runner failed to enroll its listener")

    # A bound listener is not necessarily serving. Hold this exact proof socket
    # with no HTTP bytes. Do not reconnect, or advertise a listen-only process.
    with socket.create_connection(("127.0.0.1", port), timeout=min(.25, remaining())) as proof:
        peer = proof.getsockname()[1]
        while remaining() > 0 and server.poll() is None:
            if stop_or_wait(0):
                return False
            if _owns_socket(server.pid, port, peer, timeout=min(.25, remaining())):
                return not stop_or_wait(0)
            if not _owns_socket(server.pid, port, timeout=min(.25, remaining())):
                break
            if stop_or_wait(.05):
                return False
    raise RuntimeError("The private Ollama runner did not prove an accepted connection")


def _supervise_runner(store, runner, profile=None, warm_lease=False):
    """Private child mode with EOF teardown and bounded busy/idle deadlines."""
    if store.resolve() != store or not store.is_dir() or runner.resolve() != runner or not runner.is_file():
        raise RuntimeError("Invalid local runner enrollment")
    if profile not in (None,"qwen35-creative",*MANAGED_COLD_GEMMA):
        raise RuntimeError("Unqualified isolated model profile")
    if profile is not None:
        _managed_cold_manifest(store,profile)
    models = store / "models/ollama-library"
    if models.resolve() != models or not models.is_dir():
        raise RuntimeError("Invalid local model library")
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    with tempfile.TemporaryDirectory(prefix="aetherflow-ollama-") as home:
        env = {k: v for k, v in os.environ.items() if "proxy" not in k.lower()}
        env.update(HOME=home, OLLAMA_MODELS=str(models), OLLAMA_HOST=f"127.0.0.1:{port}",
                   OLLAMA_NO_CLOUD="1", OLLAMA_NOPRUNE="1", OLLAMA_NUM_PARALLEL="1",
                   OLLAMA_MAX_LOADED_MODELS="1", OLLAMA_CONTEXT_LENGTH=str(WARM_CONTEXT),
                   OLLAMA_LOAD_TIMEOUT="60s", OLLAMA_KEEP_ALIVE=f"{WARM_IDLE_SECONDS}s")
        if profile in MANAGED_COLD_GEMMA:
            # Match the resource policy of the enrolled candidate; do not
            # reinterpret or change the Qwen supervisor's environment.
            env.update(OLLAMA_FLASH_ATTENTION="1",OLLAMA_KV_CACHE_TYPE="q8_0",
                       OLLAMA_CONTEXT_LENGTH="4096",OLLAMA_KEEP_ALIVE="0")
        if warm_lease:
            if profile != MANAGED_QAT_PROFILE:
                raise RuntimeError("Warm lease only supports the isolated QAT profile")
            qat_admission(CANDIDATE_PROFILES[profile][2] + 2 * 2**30)
            env["OLLAMA_KEEP_ALIVE"] = f"{GEMMA_WARM_SECONDS}s"
        with subprocess.Popen(["/usr/bin/sandbox-exec", "-p", PROFILE, str(runner), "serve"],
                              stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, env=env, start_new_session=True) as server:
            fd = sys.stdin.fileno()
            try:
                if warm_lease:
                    _keep_private_gemma_lease(server, port, store, runner)
                    return
                if not _wait_for_runner_enrollment(server, port, fd, time.monotonic() + 15):
                    return
                print(json.dumps({"pid": server.pid, "port": port}), flush=True)
                deadline = time.monotonic() + WARM_IDLE_SECONDS
                pending = b""
                while server.poll() is None:
                    remaining = deadline - time.monotonic()
                    if remaining <= 0:
                        return
                    if not select.select([fd], [], [], min(remaining, 1))[0]:
                        continue
                    incoming = os.read(fd, 128)
                    if not incoming:
                        return
                    pending += incoming
                    while b"\n" in pending:
                        command, pending = pending.split(b"\n", 1)
                        if command == b"busy":
                            deadline = time.monotonic() + 390
                        elif command == b"idle":
                            deadline = time.monotonic() + WARM_IDLE_SECONDS
                        else:
                            return
                    if len(pending) > 4:
                        return
            finally:
                if server.poll() is None:
                    os.killpg(server.pid, signal.SIGTERM)
                    try:
                        server.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        os.killpg(server.pid, signal.SIGKILL)
                        server.wait()


def _keep_private_gemma_lease(server, port, store, runner):
    import fcntl
    path = _warm_lease_path(store)
    fd = os.open(path.with_suffix(".lock"), os.O_CREAT | os.O_RDWR | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        # The independent lease has no Studio stdin, but must prove the same
        # exact accepted-peer identity before any model bytes can be sent.
        read_fd, write_fd = os.pipe()
        try:
            if not _wait_for_runner_enrollment(server,port,read_fd,time.monotonic()+15):
                raise RuntimeError("Warm Gemma did not enroll its local listener")
        finally:
            os.close(read_fd)
            os.close(write_fd)
        binding = (server.pid,port)
        model = CANDIDATE_PROFILES[MANAGED_QAT_PROFILE][0]
        # Warm the weights without sending project data, using the same guarded transport.
        payload = {"model":model,"prompt":"","stream":False,"keep_alive":f"{GEMMA_WARM_SECONDS}s",
                   "options":{"num_ctx":4096,"num_batch":128,"num_gpu":99}}
        _supervised_gemma_request(binding,"/api/generate",payload,120,model,4096,profile=MANAGED_QAT_PROFILE)
        if not _warm_gemma_resident(binding):
            raise RuntimeError("Warm Gemma did not retain the pinned model and context")
        data={"version":1,"pid":server.pid,"port":port,"runner":str(runner),
              "expires":int(time.time())+GEMMA_WARM_SECONDS,"manifest":MANAGED_COLD_GEMMA[MANAGED_QAT_PROFILE]}
        with tempfile.NamedTemporaryFile(dir=store, prefix=".gemma-warm-", delete=False) as output:
            temp = Path(output.name)
            output.write(json.dumps(data).encode())
        try:
            os.replace(temp,path)
            inode=path.stat().st_ino
            print(json.dumps({"ready":True,"pid":server.pid,"expires":data["expires"]}),flush=True)
            until=time.monotonic()+GEMMA_WARM_SECONDS
            while server.poll() is None and time.monotonic()<until and path.exists():
                time.sleep(.5)
        finally:
            temp.unlink(missing_ok=True)
            if path.exists() and "inode" in locals() and path.stat().st_ino==inode:
                path.unlink()
    finally:
        os.close(fd)


def _decode_provider_json(raw, require_unique_keys=False):
    if not require_unique_keys:
        return json.loads(raw)
    def unique(pairs):
        out={}
        for key,value in pairs:
            if key in out:
                raise ValueError("AF_PROVIDER_OUTPUT: duplicate keys")
            out[key]=value
        return out
    return json.loads(raw,object_pairs_hook=unique)


def _decode_managed_response(result, endpoint, require_unique_keys=False):
    if not isinstance(result, dict):
        raise ValueError("AF_PROVIDER_WIRE: unexpected response envelope")
    if endpoint == "/api/chat":
        return result.get("message")
    if not isinstance(result.get("response"), str):
        raise ValueError("AF_PROVIDER_OUTPUT: missing response string")
    try:
        return _decode_provider_json(result["response"],require_unique_keys)
    except json.JSONDecodeError as exc:
        raise ValueError("AF_PROVIDER_OUTPUT: invalid JSON") from exc


def qat_admission(minimum_bytes):
    # Match the accepted scratch trial's three pre-load samples. The existing
    # in-flight resource guard still independently rejects pressure/swap growth.
    samples = []
    for _ in range(3):
        samples.append(model_memory_snapshot())
        if len(samples) < 3:
            time.sleep(.3)
    if any(s.get("pressureLevel") != 1 or s["availableBytes"] < minimum_bytes for s in samples):
        raise RuntimeError("Isolated Gemma QAT preflight refused: low headroom or memory pressure")
    if max(s["swapBytes"] for s in samples) - min(s["swapBytes"] for s in samples) > 256 * 2**20:
        raise RuntimeError("Isolated Gemma QAT preflight refused: unstable swap")
    return min(s["availableBytes"] for s in samples)


def request_plan(prompt, system, schema, store, log, runtime_home, *, context, prediction, timeout, server_new_session=True, memory_wait=0, chat_messages=None, chat_tools=None, chat_schema=None, model_profile="qwen", thinking=None, require_unique_keys=False):
    if thinking is not None and (not isinstance(thinking, bool) or model_profile != "qwen35-creative"):
        raise ValueError("Thinking override requires the enrolled 9B creative language profile")
    max_context,max_prediction=CANDIDATE_LIMITS.get(model_profile,(8192,2048))
    if model_profile in GUARDED_PROFILES and (not isinstance(context,int) or isinstance(context,bool) or not 1 <= context <= max_context or not isinstance(prediction,int) or isinstance(prediction,bool) or not 1 <= prediction <= max_prediction):
        raise ValueError("Mistral trial exceeds its enrolled context/output resource limits")
    memory_floor = CANDIDATE_PROFILES[model_profile][2] + 2 * 2**30 if model_profile in CANDIDATE_PROFILES else MISTRAL_MIN_AVAILABLE_MEMORY if model_profile in MISTRAL_PROFILES else 12 * 2**30 if model_profile in ("qwen35-creative", "qwen35-vision") else 24 * 2**30 if model_profile == "qwen3-creative" else MIN_AVAILABLE_MEMORY
    managed = _managed_runner(model_profile)
    comparison=bool(os.environ.get("AETHERFLOW_CREATIVE_COLD_BINDING"))
    managed_gemma=comparison and model_profile in MANAGED_COLD_GEMMA
    qat_warm = _gemma_warm_requested() and model_profile == MANAGED_QAT_PROFILE
    if model_profile == MANAGED_QAT_PROFILE:
        if not comparison or managed is None:
            raise RuntimeError("Gemma QAT requires an authenticated isolated runner binding")
        if qat_warm:
            if _warm_gemma_admission(managed) is None:
                raise RuntimeError("Warm Gemma is unloaded; restart the isolated warm runner")
            context = 4096
        else:
            qat_admission(memory_floor)
    if comparison:_managed_cold_manifest(store,model_profile)
    warm_reused = managed is not None and not comparison and _resident_model(managed)
    if warm_reused:
        _check_warm_memory(managed)
    elif not qat_warm:
        wait_for_memory(memory_wait, minimum_available=memory_floor,
                        **({"reclaimable": True} if model_profile in GUARDED_PROFILES else {}))
    if managed is not None and not comparison:
        context = WARM_CONTEXT
    profiles = {"qwen": (MODEL, "ollama-storyboard", "qwen2.5-coder/7b"),
                "vision": ("llava:latest", "ollama-library", "llava/latest"),
                "qwen3-creative": ("qwen3-coder:30b", "ollama-library", "qwen3-coder/30b"),
                "qwen35-creative": ("qwen3.5:9b", "ollama-library", "qwen3.5/9b"),
                "qwen35-vision": ("qwen3.5:9b", "ollama-library", "qwen3.5/9b"),
                "mistral-creative": ("mistral-small3.2:24b", "ollama-library", "mistral-small3.2/24b"),
                "mistral-vision": ("mistral-small3.2:24b", "ollama-library", "mistral-small3.2/24b")}
    profiles.update({key:(model,"ollama-library",tag) for key,(model,tag,_) in CANDIDATE_PROFILES.items()})
    if model_profile not in profiles:
        raise ValueError("Unregistered local inference profile")
    model, directory, tag = profiles[model_profile]
    models = store / "models" / directory
    manifest = models / "manifests/registry.ollama.ai/library" / tag
    if not manifest.is_file():
        raise ValueError(f"The enrolled local model {model} is missing")
    if manifest.resolve()!=manifest:
        raise ValueError("The local model manifest is redirected")
    manifest_data = json.loads(manifest.read_text())
    config_correction_applied = False
    for item in [manifest_data["config"], *manifest_data["layers"]]:
        digest = item["digest"]
        if len(digest) != 71 or not digest.startswith("sha256:") or any(c not in "0123456789abcdef" for c in digest[7:]):
            raise ValueError("The local model manifest has an invalid content digest")
        path = models / "blobs" / digest.replace(":", "-")
        expected_size = item["size"]
        # The official qwen3-coder:30b manifest advertises539bytes for this
        # exact542-byte upstream config. Accept only its pinned authentic bytes,
        # never arbitrary size mismatches or a weakened weight-file check.
        corrected_config = (model_profile == "qwen3-candidate" and digest == "sha256:24a94682582c6045f4950846fc7711479dcecb478b86759f0306a2ef8484d318" and expected_size == 539)
        if corrected_config:
            config_correction_applied = True
            expected_size = 542
        if path.resolve() != path or not path.is_file() or path.stat().st_size != expected_size:
            raise ValueError("The local model is incomplete")
        if corrected_config:
            import hashlib
            if hashlib.sha256(path.read_bytes()).hexdigest() != digest[7:]:
                raise ValueError("The enrolled upstream config correction failed checksum verification")
    options={"temperature":0,"seed":42,"num_ctx":context,"num_predict":prediction,"num_gpu":99}
    request = dict(model=model, system=system, prompt=prompt, format=schema, stream=False, keep_alive=f"{WARM_IDLE_SECONDS}s" if managed else 0, options=options)
    if model_profile=="qwen35-creative":
        # Match the enrolled model's documented mode-specific general-task sampling.
        # Rust still validates every proposal; this selects no design or operation.
        deliberate = thinking is not False
        options.update(temperature=1.0 if deliberate else .7,top_p=.95 if deliberate else .8,top_k=20,min_p=0.0,presence_penalty=1.5,repeat_penalty=1)
    if model_profile in GUARDED_PROFILES:
        options.update(temperature=.15 if model_profile=="mistral-creative" else 0, num_batch=128)

    endpoint = "/api/generate"
    if chat_messages is not None or chat_tools is not None:
        if not isinstance(chat_messages, list) or not isinstance(chat_tools, list):
            raise ValueError("Invalid local chat messages or tools")
        endpoint = "/api/chat"
        request = dict(model=model, messages=chat_messages, tools=chat_tools,
                       stream=False, keep_alive=f"{WARM_IDLE_SECONDS}s" if managed else 0, options=options)
        if chat_schema is not None:
            if not isinstance(chat_schema, dict):
                raise ValueError("Invalid local chat response schema")
            request["format"] = chat_schema
    if qat_warm:
        request["keep_alive"] = f"{GEMMA_WARM_SECONDS}s"
    if model_profile=="qwen35-creative":request["think"]=thinking is not False
    if model_profile=="qwen35-vision":request["think"]=False
    if model_profile in CANDIDATE_PROFILES and model_profile!="qwen3-candidate":request["think"]=False
    if managed is not None:
        try:
            gemma_facts={}
            if managed_gemma:
                result,gemma_facts=_supervised_gemma_request(managed,endpoint,request,timeout,model,context,profile=model_profile)
            elif comparison:
                result,resources=guarded_model_response(
                    lambda:_managed_json(managed,endpoint,data=json.dumps(request).encode(),timeout=timeout),
                    timeout,model_pid=managed[0])
                gemma_facts={"resourceGuard":resources}
            else:
                result = _managed_json(managed, endpoint, data=json.dumps(request).encode(), timeout=timeout)
        except json.JSONDecodeError as exc:
            raise ValueError("AF_PROVIDER_WIRE: invalid HTTP JSON envelope") from exc
        except TimeoutError as exc:
            raise RuntimeError("AF_PROVIDER_HTTP: timeout") from exc
        except (OSError, http.client.HTTPException) as exc:
            raise RuntimeError("AF_PROVIDER_HTTP: connection or framing failure") from exc
        if not isinstance(result, dict):
            raise ValueError("AF_PROVIDER_WIRE: unexpected response envelope")
        if result.get("model") != model:
            raise ValueError("The supervised local runner returned a different model")
        if result.get("done_reason") != "stop":
            raise ValueError(incomplete_response_error(result, profile=model_profile, context=context, prediction=prediction))
        receipt = {key: result.get(key) for key in (
            "model", "total_duration", "load_duration", "prompt_eval_count", "prompt_eval_duration", "eval_count", "eval_duration")}
        receipt.update(runnerPid=managed[0], runnerReused=warm_reused, residencyIdleSeconds=WARM_IDLE_SECONDS,
                       contextTokens=context)
        receipt.update(gemma_facts)
        if comparison:
            receipt.update(comparisonProfile=model_profile,requestedContextTokens=context,
                           residentReuse=qat_warm,priorWorkerReusable=qat_warm)
            # Requested num_ctx is not a measurement of runtime context.
            receipt.pop("contextTokens",None)
        value = _decode_managed_response(result, endpoint, require_unique_keys)
        if not isinstance(value, dict):
            raise ValueError("Local Qwen omitted the structured response")
        return value, receipt

    with socket.socket() as connection:
        connection.bind(("127.0.0.1", 0))
        port = connection.getsockname()[1]
    origin = f"http://127.0.0.1:{port}"
    opener = build_opener(ProxyHandler({}))
    runtime_home.mkdir()
    env = dict(os.environ, HOME=str(runtime_home), OLLAMA_MODELS=str(models), OLLAMA_HOST=f"127.0.0.1:{port}",
               OLLAMA_NO_CLOUD="1", OLLAMA_NOPRUNE="1", OLLAMA_NUM_PARALLEL="1",
               OLLAMA_MAX_LOADED_MODELS="1", OLLAMA_CONTEXT_LENGTH=str(context),
               OLLAMA_LOAD_TIMEOUT="60s", OLLAMA_KEEP_ALIVE="0", NO_PROXY="127.0.0.1")
    if model_profile in GUARDED_PROFILES:
        env.update(OLLAMA_FLASH_ATTENTION="1", OLLAMA_KV_CACHE_TYPE="q8_0")
    env = {k:v for k,v in env.items() if "proxy" not in k.lower()}
    runner = QWEN35_OLLAMA if model_profile in ("qwen35-creative", "qwen35-vision", *GUARDED_PROFILES) else OLLAMA
    bundle_runner = os.environ.get("AETHERFLOW_CREATIVE_OLLAMA")
    if bundle_runner:
        candidate = Path(bundle_runner)
        if not candidate.is_absolute() or candidate.resolve() != candidate or not candidate.is_file():
            raise ValueError("The enrolled bundled Ollama executable is unavailable")
        runner = str(candidate)
    with log.open("xb") as output:
        with subprocess.Popen(["/usr/bin/sandbox-exec", "-p", PROFILE, runner, "serve"],
                              stdout=output, stderr=output, env=env, start_new_session=server_new_session) as server:
            try:
                deadline=time.monotonic()+14
                while True:
                    if server.poll() is not None or time.monotonic()>=deadline:
                        raise RuntimeError("Temporary loopback local inference runner did not start")
                    try:
                        with opener.open(origin+"/api/tags",timeout=1) as stream:
                            entries=json.loads(stream.read(16384))["models"]
                        if not any(entry["name"]==model for entry in entries):
                            raise RuntimeError("Temporary runner did not find the enrolled model")
                        break
                    except (URLError, TimeoutError):
                        time.sleep(.2)
                req=Request(origin+endpoint, data=json.dumps(request).encode(),
                            headers={"Content-Type":"application/json"})
                def read_response():
                    with opener.open(req, timeout=timeout) as response:
                        return json.loads(response.read(512 * 1024))
                resource_guard = None
                if model_profile in GUARDED_PROFILES:
                    result,resource_guard=guarded_model_response(read_response,timeout,model_pid=server.pid)
                else:
                    result=read_response()
                if result["done_reason"]!="stop":
                    raise ValueError(incomplete_response_error(result,profile=model_profile,context=context,prediction=prediction))
                receipt={key: result.get(key) for key in (
                    "model","total_duration","load_duration","prompt_eval_count","prompt_eval_duration","eval_count","eval_duration")}
                if resource_guard is not None:
                    receipt["resourceGuard"]=resource_guard
                if config_correction_applied:
                    receipt["upstreamConfigSizeCorrection"]={"sha256":"24a94682582c6045f4950846fc7711479dcecb478b86759f0306a2ef8484d318","manifestBytes":539,"verifiedBytes":542}
                if endpoint == "/api/chat":
                    message = result.get("message")
                    if not isinstance(message, dict):
                        raise ValueError("Local Qwen omitted its chat message")
                    return message,receipt
                try:
                    action = _decode_provider_json(result["response"],require_unique_keys)
                except (json.JSONDecodeError, TypeError) as exc:
                    raise ValueError("Local Qwen returned invalid JSON; check decoder-schema compatibility") from exc
                return action,receipt
            finally:
                if server.poll() is None:
                    (os.killpg(server.pid,signal.SIGTERM) if server_new_session else server.terminate())
                    try:
                        server.wait(timeout=6)
                    except subprocess.TimeoutExpired:
                        (os.killpg(server.pid,signal.SIGKILL) if server_new_session else server.kill())
                        server.wait()


def plan(prompt, catalog, store, log, runtime_home):
    system = (
        "Create an editable storyboard plan for a local animation application. "
        "Use only the exact action IDs below. Return JSON only. Use one to three shots. "
        "Each shot has action, title, frames (total ticks including a possible start hold), "
        "hold (integer initial hold ticks, zero if absent), and note (the director's direction). "
        "Codes or details outside the catalog must go in unsupported. Never invent an action or pretend to apply arbitrary new pose or camera changes. "
        "Honor explicit timing at 24 fps, including any hold. Keep shots between 8 and 48 frames, total at most 96. "
        "Use 23 frames for an untimed sneak plus six-frame hold and 12 frames for an untimed still shot. "
        "Available actions with descriptions: " + json.dumps({key: definition["description"] for key,definition in catalog.items()})
    )
    return request_plan(prompt, system, SCHEMA, store, log, runtime_home,
                        context=2048, prediction=720, timeout=105)


if __name__ == "__main__":
    if len(sys.argv)==4 and sys.argv[1]=="--supervise-runner":
        _supervise_runner(Path(sys.argv[2]),Path(sys.argv[3]))
    elif len(sys.argv)==4 and sys.argv[1]=="--supervise-warm-gemma26qat":
        _supervise_runner(Path(sys.argv[2]),Path(sys.argv[3]),MANAGED_QAT_PROFILE,warm_lease=True)
    elif len(sys.argv)==4 and sys.argv[1] in ("--supervise-cold-gemma12","--supervise-cold-qwen35","--supervise-cold-gemma26qat"):
        _supervise_runner(Path(sys.argv[2]),Path(sys.argv[3]),{
            "--supervise-cold-gemma12": MANAGED_GEMMA_PROFILE,
            "--supervise-cold-qwen35": "qwen35-creative",
            "--supervise-cold-gemma26qat": MANAGED_QAT_PROFILE,
        }[sys.argv[1]])
    else:
        sys.exit("Expected native supervised runner invocation")
