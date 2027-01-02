#!/usr/bin/env python3
"""Local terminal adapter for an explicitly authorized AetherFlow project.

One persistent signed afs-mcp child, one registered mailbox claimant. No
model calls, cloud transport, shell execution, or automatic document edits.
The terminal operator (or a local client using JSON lines) chooses all replies
and native tool requests; the native AetherFlow owner enforces its own grant.
"""
import argparse
import json
import os
import pathlib
import plistlib
import select
import signal
import stat
import subprocess
import sys
import time

MAX_REQUEST = 131072
MAX_RESPONSE = 33554432
POLL_SECONDS = 2.0


class ClientError(Exception):
    pass


class NativeSession:
    def __init__(self, app, endpoint, compact=False, history=True, detailed_errors=False, vision=False):
        self.detailed_errors = detailed_errors
        self.vision = vision
        app = pathlib.Path(app).resolve(strict=True)
        endpoint = pathlib.Path(endpoint)
        if not endpoint.is_absolute() or endpoint.resolve(strict=True) != endpoint:
            raise ClientError("Choose the exact private connection file shown by AetherFlow.")
        meta = endpoint.lstat()
        if not stat.S_ISREG(meta.st_mode) or meta.st_mode & 0o077 or meta.st_uid != os.geteuid():
            raise ClientError("The connection file must be private and owned by this user.")
        # The signed native executable owns all bearer access and RPC authentication.
        # Never read or print the connection file.
        binary = app / "Contents" / "MacOS" / "afs-mcp"
        if sys.platform != "darwin" or not app.is_dir() or not binary.is_file() or binary.resolve() != binary:
            raise ClientError("Choose a supported signed AetherFlow macOS application.")
        with (app / "Contents" / "Info.plist").open("rb") as f:
            metadata = plistlib.load(f)
        if not str(metadata.get("CFBundleIdentifier", "")).startswith("org.aetherflow.studio") or metadata.get("CFBundleExecutable") != "aetherflow-studio":
            raise ClientError("Choose the AetherFlow Studio application.")
        result = subprocess.run(["/usr/bin/codesign", "--verify", "--deep", "--strict", str(app)],
                                stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=30)
        if result.returncode:
            raise ClientError("AetherFlow signature verification failed.")
        self.proc = subprocess.Popen([str(binary), "--live-compact" if compact else "--live", str(endpoint)],
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                     stderr=subprocess.DEVNULL, bufsize=0)
        self.buffer = bytearray()
        self.rpc_id = 0
        self.registered = False
        self.job = None
        self.allowed = set()
        self.owner = None
        self.last_content = []
        try:
            self.rpc("initialize", {"protocolVersion": "2025-11-25",
                                   "clientInfo": {"name": "AetherFlow local terminal", "version": "1"},
                                   "capabilities": {}})
            self.write({"jsonrpc": "2.0", "method": "notifications/initialized"})
            catalog = self.rpc("tools/list", {})["tools"]
            self.catalog = catalog
            self.allowed = {row["name"] for row in catalog}
            inbox = next((row for row in catalog if row["name"] == "aetherflow.assistantMessages"), {})
            self.history_supported = history and "registerWithHistory" in inbox.get("inputSchema", {}).get("properties", {}).get("action", {}).get("enum", [])
            context = self.tool("aetherflow.session", {})
            if not context.get("liveEditor") or not context.get("externalAssistantPromptInbox"):
                raise ClientError("This assistant connection does not support messages yet.")
            self.owner = context["sessionId"]
            if "aetherflow.assistantMessages" not in self.allowed:
                raise ClientError("This assistant connection does not support messages yet.")
            actions=inbox.get("inputSchema",{}).get("properties",{}).get("action",{}).get("enum",[])
            if vision:
                action="registerWithHistoryAndVision" if self.history_supported else "registerWithVision"
                if action not in actions:
                    raise ClientError("This native connection does not support vision attachments.")
                receipt=self.mailbox(action)
                self.registered=True
                if receipt.get("imageAttachmentsSupported") is not True:
                    raise ClientError("Native vision registration was not acknowledged.")
            else:
                self.mailbox("registerWithHistory" if self.history_supported else "register")
            self.registered = True
        except BaseException:
            self.close()
            raise

    def write(self, request):
        raw = json.dumps(request, ensure_ascii=False, separators=(",", ":")).encode("utf-8") + b"\n"
        if len(raw) > MAX_REQUEST:
            raise ClientError("The request is too large.")
        try:
            data = memoryview(raw)
            while data:
                written = self.proc.stdin.write(data)
                if not written:
                    raise OSError("Native stdin closed")
                data = data[written:]
            self.proc.stdin.flush()
        except (OSError, ValueError) as exc:
            raise ClientError("The AetherFlow connection closed.") from exc

    def readline(self, timeout=130):
        deadline = time.monotonic() + timeout
        while True:
            end = self.buffer.find(b"\n")
            if end >= 0:
                if end + 1 > MAX_RESPONSE:
                    raise ClientError("The native response exceeded its limit.")
                line = bytes(self.buffer[:end])
                del self.buffer[:end + 1]
                return line
            if len(self.buffer) > MAX_RESPONSE:
                raise ClientError("The native response exceeded its limit.")
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([self.proc.stdout], [], [], remaining)[0]:
                raise ClientError("The AetherFlow connection timed out.")
            block = os.read(self.proc.stdout.fileno(), 65536)
            if not block:
                raise ClientError("The AetherFlow connection closed.")
            self.buffer.extend(block)

    def rpc(self, method, params, timeout=130):
        self.rpc_id += 1
        request_id = self.rpc_id
        self.write({"jsonrpc": "2.0", "id": request_id, "method": method, "params": params})
        try:
            response = json.loads(self.readline(timeout))
        except (ValueError, UnicodeError) as exc:
            raise ClientError("The native connection returned an invalid response.") from exc
        if response.get("id") != request_id or "error" in response:
            raise ClientError("AetherFlow refused this request.")
        return response["result"]

    def tool(self, name, arguments, timeout=130):
        if name not in self.allowed:
            raise ClientError("This tool isn't available for the authorized connection.")
        if name == "aetherflow.renderJob" and (self.job != arguments.get("jobId") or arguments.get("action") not in ("poll","cancel")):
            raise ClientError("Choose the current native preview job.")
        result = self.rpc("tools/call", {"name": name, "arguments": arguments}, timeout)
        self.last_content = []
        if result.get("isError"):
            if name == "aetherflow.renderJob":
                self.job = None
            # Preserve a generic artist-facing refusal; the operator's native
            # scoped tool can still be diagnosed independently if needed.
            if self.detailed_errors:
                rows=result.get("content",[])
                if rows and isinstance(rows[0],dict):
                    try:
                        detail=json.loads(rows[0].get("text",""))
                        if isinstance(detail,dict):
                            code=detail.get("code","")
                            field=detail.get("path",detail.get("field",""))
                            message=detail.get("message","")
                            raise ClientError(f"{code} {field}: {message}"[:1200])
                    except (ValueError,TypeError):
                        pass
            raise ClientError("AetherFlow refused the requested action.")
        value = result.get("structuredContent", {})
        self.last_content = [v for v in result.get("content", []) if v.get("type") == "image"]
        if name in ("aetherflow.render","aetherflow.export") and value.get("status") == "running":
            self.job = value.get("jobId")
        elif name == "aetherflow.renderJob" and value.get("status") != "running":
            self.job = None
        return value

    def mailbox(self, action, timeout=130, **fields):
        return self.tool("aetherflow.assistantMessages", {"action": action, **fields}, timeout)

    def close(self):
        if self.registered and self.proc.poll() is None:
            # Explicit Stop first asks the existing native renderer to
            # cancel, then retires this same claimant. Never wait indefinitely.
            if self.job is not None:
                try:
                    self.tool("aetherflow.renderJob",{"jobId":self.job,"action":"cancel"},timeout=2)
                    deadline=time.monotonic()+4
                    while self.job is not None and time.monotonic()<deadline:
                        time.sleep(.1)
                        self.tool("aetherflow.renderJob",{"jobId":self.job,"action":"poll"},timeout=2)
                except Exception:
                    pass
            if self.job is None:
                try:
                    self.mailbox("unregister",timeout=3)
                except Exception:
                    pass
            self.registered = False
        if self.proc.poll() is None:
            try:
                self.proc.stdin.close()
                self.proc.wait(timeout=3)
            except (OSError, subprocess.TimeoutExpired):
                self.proc.terminate()
                try:
                    self.proc.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    self.proc.kill()
                    self.proc.wait()
        if self.proc.stdout:
            self.proc.stdout.close()


def run(session, json_lines=False):
    active = None
    next_poll = 0.0
    ready = False
    input_buffer = bytearray()

    def event(kind, **fields):
        if json_lines:
            print(json.dumps({"event": kind, **fields}, ensure_ascii=False), flush=True)
        elif kind == "ready":
            print("Connection ready for messages from AetherFlow. Open your assistant separately if needed.", flush=True)
        elif kind == "prompt":
            history=fields.get("conversationHistory", [])
            if history:
                print("\nRecent conversation (context only):", flush=True)
                for item in history:
                    print(("Artist: " if item["role"] == "user" else "Assistant: ") + item["text"], flush=True)
            print("\nArtist: " + fields["text"], flush=True)
            print("Type a reply, or /stop to disconnect.", flush=True)
        elif kind == "cancelled":
            print("That message was cancelled or expired.", flush=True)
        elif kind == "replied":
            print("Reply sent.", flush=True)
        elif kind == "error":
            print(fields["message"], flush=True)
        elif kind == "closed":
            print("Disconnected.", flush=True)

    try:
        while True:
            now = time.monotonic()
            if session.job is None and now >= next_poll:
                value = session.mailbox("poll")
                next_poll = time.monotonic() + POLL_SECONDS
                if value.get("status") == "accepted":
                    if value.get("sessionId") != session.owner:
                        raise ClientError("The project connection changed. Reconnect explicitly.")
                    prompt_id = value["promptId"]
                    if active != prompt_id:
                        active = prompt_id
                        event("prompt", promptId=prompt_id, text=value["text"],
                              sessionId=value["sessionId"], compositionId=value["compositionId"],
                              originRevision=value["originRevision"], currentRevision=value["currentRevision"],
                              **({"conversationHistory": value["conversationHistory"]} if session.history_supported and "conversationHistory" in value else {}),
                              **({"selectionContext":value["selectionContext"],"selectionChangedSinceSubmission":value.get("selectionChangedSinceSubmission"),"selectionReviewGuidance":value.get("selectionReviewGuidance")} if "selectionContext" in value else {}))
                elif value.get("status") == "waiting":
                    if active is not None:
                        event("cancelled")
                        active = None
                    if not ready:
                        event("ready")
                        ready = True
                else:
                    raise ClientError("The message connection is no longer available.")
            timeout = 0.25 if session.job is not None else max(0.0, next_poll - time.monotonic())
            if not select.select([sys.stdin], [], [], timeout)[0]:
                continue
            block = os.read(sys.stdin.fileno(), 65536)
            if not block:
                break
            input_buffer.extend(block)
            if len(input_buffer) > MAX_REQUEST:
                raise ClientError("The local client input is too large.")
            while b"\n" in input_buffer:
                end = input_buffer.index(b"\n")
                line = bytes(input_buffer[:end]).decode("utf-8").rstrip("\r")
                del input_buffer[:end + 1]
                if not line.strip():
                    continue
                try:
                    request = json.loads(line) if json_lines else (
                        {"action": "stop"} if line == "/stop" else {"action": "reply", "text": line}
                    )
                    if not isinstance(request, dict):
                        raise ClientError("Enter one local client request.")
                    operation = request.get("action")
                    if operation == "stop" and set(request) == {"action"}:
                        return
                    if operation == "reply" and set(request) == {"action", "text"}:
                        if active is None:
                            raise ClientError("There is no active artist message.")
                        text = request["text"]
                        if not isinstance(text, str) or not text.strip() or len(text) > 2000:
                            raise ClientError("Enter a reply of up to 2000 characters.")
                        if session.job is not None:
                            raise ClientError("Finish the current native preview before replying.")
                        # Check the real current receipt before accepting delayed
                        # terminal input; a cancellation cannot be turned into a reply.
                        state = session.mailbox("poll")
                        if state.get("status") != "accepted" or state.get("promptId") != active:
                            active = None
                            event("cancelled")
                            continue
                        session.mailbox("reply", promptId=active, text=text)
                        active = None
                        event("replied")
                        continue
                    if json_lines and operation == "tool" and set(request) == {"action","name","arguments"}:
                        # Explicit trusted local caller only, not a text-derived
                        # command. Native grant/prepare/evidence checks unchanged.
                        if active is None:
                            raise ClientError("Wait for a real accepted artist message before editing.")
                        name, arguments = request["name"], request["arguments"]
                        if not isinstance(name, str) or not isinstance(arguments, dict) or name == "aetherflow.assistantMessages":
                            raise ClientError("Choose a native tool and its arguments.")
                        if session.job is not None and name != "aetherflow.renderJob":
                            raise ClientError("Finish or cancel the existing native preview first.")
                        if session.job is None:
                            state = session.mailbox("poll")
                            if state.get("status") != "accepted" or state.get("promptId") != active:
                                active = None
                                event("cancelled")
                                continue
                        value = session.tool(name, arguments)
                        # Preserve actual native images for local review. Never
                        # write them to hidden files or upload them.
                        event("toolResult", name=name, value=value, images=session.last_content)
                        continue
                    raise ClientError("Unknown local client request.")
                except (ClientError, ValueError, UnicodeError) as exc:
                    event("error", message=str(exc) if isinstance(exc, ClientError) else "Invalid local client request.")
    finally:
        session.close()
        event("closed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--app", required=True, help="Signed AetherFlow macOS app")
    parser.add_argument("--connection", required=True, help="Exact private connection file shown by AetherFlow")
    parser.add_argument("--json-lines", action="store_true", help="Explicit local client protocol; no model is invoked")
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    try:
        run(NativeSession(args.app, args.connection), args.json_lines)
    except KeyboardInterrupt:
        return 0
    except (ClientError, OSError, subprocess.SubprocessError, KeyError):
        message = "Unable to continue the authorized AetherFlow connection."
        if args.json_lines:
            print(json.dumps({"event": "error", "message": message}), flush=True)
        else:
            print(message, file=sys.stderr, flush=True)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
