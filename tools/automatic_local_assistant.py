#!/usr/bin/env python3
"""Explicit local-only Ollama assistant host for a scoped AetherFlow connection.
No Qwen CLI, cloud account, shell-generated commands, or external API is needed.
Read-only by default; explicitly authorized experimental authoring uses native scratch and commit.
"""
import argparse
import base64
import random
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import uuid

from external_assistant_client import ClientError, NativeSession
from local_model_admission import admission, probe_payload, verify_tool_probe, vision_payload, verify_vision_probe
from creative_local_harness import CreativeHarness, MODEL_TOOLS, GUIDANCE

POLL = 0.5
MAX_REPLY = 2000
MAX_BODY = 12 * 1024 * 1024
MAX_TEXT_CONTEXT = 128 * 1024
MAX_TOOL_ROUNDS = 5
READ_ONLY = {"aetherflow.session", "composition.inspect", "layer.inspect", "project.inspect", "aetherflow.capabilities"}
SYSTEM = ("You are the local AetherFlow project assistant. Respond to the artist's message "
          "using actual authorized native inspection when asked about the project. "
          "Discover layer IDs and composition identity from tools; never invent state. "
          "Answer plainly within 1200 characters.")


def event(kind, **fields):
    print(json.dumps({"event": kind, **fields}, ensure_ascii=False), flush=True)


def stop_process(child):
    if child is None or child.poll() is not None:
        return
    os.killpg(child.pid, signal.SIGTERM)
    try:
        child.wait(timeout=2)
    except subprocess.TimeoutExpired:
        os.killpg(child.pid, signal.SIGKILL)
        child.wait(timeout=2)


class LocalTurn:
    """One real Ollama HTTP request per tool round. Kill exact owned child on cancel."""
    def __init__(self, model, prompt, tool_list, session=None, authoring=False, vision=False):
        self.model = model["tag"]
        self.keep_alive=model["keepAlive"]
        self.authoring=authoring
        self.vision=vision
        self.harness=None
        self.prompt_id = prompt["promptId"]
        self.messages = [{"role": "system", "content": (GUIDANCE if authoring else SYSTEM + " You are read-only; never claim edits.")}]
        if "selectionContext" in prompt:
            self.messages.append({"role":"system","content":"Native artist selection at Send (read-only context, not permission): "+json.dumps({"selectionContext":prompt["selectionContext"],"selectionChangedSinceSubmission":prompt.get("selectionChangedSinceSubmission"),"guidance":prompt.get("selectionReviewGuidance")},separators=(",",":"))})
        for row in prompt.get("conversationHistory", []):
            self.messages.append({"role": row["role"], "content": row["text"]})
        user={"role":"user","content":prompt["text"]}
        attachments=prompt.get("imageAttachments",[])
        if attachments:
            if not vision: raise ClientError("This model has not passed local image recognition.")
            user["images"]=validated_attachments(attachments)
        self.messages.append(user)
        self.tools = [{"type": "function", "function": {
            "name": name.replace(".", "_"), "description": row.get("description", ""),
            "parameters": row["inputSchema"]}}
            for name, row in tool_list.items()]
        self.tool_map = {name.replace(".", "_"): name for name in tool_list}
        if authoring or vision:
            self.harness=CreativeHarness(session,self.prompt_id,authoring=authoring)
            self.tools=MODEL_TOOLS if authoring else [tool for tool in MODEL_TOOLS if tool["function"]["name"]!="creative_contract"]
            if not authoring:
                self.messages[0]["content"]=SYSTEM+" You are inspection-only. Discover native contracts with discover_native and call them through native_call. For geometry or placement use native independent Layout Quarter (neutral geometry, not actual shaded colors); for isolated 2D text use native Layers Quarter with exact known IDs. For actual color/lighting/material comparison prefer native inspection mode full with explicit original composition-pixel region at divisor1; no silent fallback on refusal. You can render an authorized actual full-frame or native Full-mode ROI sample then request a matched reference crop with aetherflow.compareReference, if an artist reference was attached. This is not pixel visibility or light-causality proof. Never claim edits."
        self.rounds = 0
        self.child = None
        self.output = None
        self.started = time.monotonic()
        self.start()

    def start(self):
        self.rounds += 1
        if self.rounds > (20 if self.authoring else MAX_TOOL_ROUNDS):
            raise ClientError("The local assistant reached its inspection limit.")
        payload_obj={"model": self.model, "messages": self.messages,
            "tools": self.tools, "stream": False, "think": False,
            "options": {"num_ctx": 16384 if self.authoring else 8192, "num_predict": 1024 if self.authoring else 512, "temperature": 0.1}}
        if self.keep_alive is not None: payload_obj["keep_alive"]=self.keep_alive
        # Bound text separately; base64 image bytes are not text context. Drop
        # prior completed discovery results only when explicitly superseded by
        # a new turn, never silently truncate an active native receipt.
        text_bytes=len(json.dumps({**payload_obj,"messages":[{k:v for k,v in m.items() if k!="images"} for m in self.messages]}).encode())
        if text_bytes>MAX_TEXT_CONTEXT:
            raise ClientError("Local assistant reached its bounded context. Continue with a narrower next request.")
        payload = json.dumps(payload_obj,separators=(",", ":")).encode()
        if len(payload) > MAX_BODY:
            raise ClientError("The local assistant context is too large.")
        self.output = tempfile.TemporaryFile()
        # -q disables curl config; no proxy, redirects, or remote address.
        self.child = subprocess.Popen(
            ["/usr/bin/curl", "-q", "--noproxy", "*", "--proto", "=http",
             "--silent", "--show-error", "--fail", "--max-time", "120",
             "--max-filesize", str(MAX_BODY), "-H", "Content-Type: application/json",
             "--data-binary", "@-", "http://127.0.0.1:11434/api/chat"],
            stdin=subprocess.PIPE, stdout=self.output, stderr=subprocess.DEVNULL,
            start_new_session=True, env={"PATH": "/usr/bin:/bin"})
        try:
            self.child.stdin.write(payload)
            self.child.stdin.close()
        except BaseException:
            self.cancel()
            raise

    def cancel(self):
        stop_process(self.child)
        self.child = None
        if self.output:
            self.output.close()
            self.output = None

    def result(self):
        if self.child.poll() is None:
            return None
        status = self.child.returncode
        self.output.seek(0)
        data = self.output.read(MAX_BODY + 1)
        self.cancel()
        if status != 0 or len(data) > MAX_BODY:
            raise ClientError("The local model did not return a valid response.")
        response = json.loads(data)
        if response.get("model") != self.model or not response.get("done"):
            raise ClientError("The selected local model did not finish.")
        message = response.get("message", {})
        if message.get("role") != "assistant":
            raise ClientError("The local model returned an invalid response.")
        return message

    def tools_response(self, message, session):
        calls = message.get("tool_calls", [])
        if not isinstance(calls, list) or not 1 <= len(calls) <= 3:
            raise ClientError("The local assistant returned unsupported tool requests.")
        # Preserve only actual Ollama function requests, never hidden thinking.
        self.messages.append({"role": "assistant", "content": message.get("content", ""),
                              "tool_calls": calls})
        for call in calls:
            current = session.mailbox("poll", timeout=8)
            if current.get("status") != "accepted" or current.get("promptId") != self.prompt_id:
                raise ClientError("The artist cancelled this request.")
            fn = call.get("function", {})
            name = self.tool_map.get(fn.get("name"))
            args = fn.get("arguments")
            if self.harness is not None:
                output=self.harness.call(fn.get("name"),args)
                event("nativeTool", name=args.get("name",fn.get("name")) if isinstance(args,dict) else fn.get("name"),promptId=self.prompt_id,status=output.get("status"),revision=output.get("revision"),previewId=output.get("previewId"),committed=output.get("committed"))
            elif not name or not isinstance(args, dict) or (session.job is not None and name != "aetherflow.renderJob"):
                output = {"error": "Choose an authorized native inspection tool and exact arguments."}
            else:
                try:
                    output = session.tool(name, args, timeout=10)
                    event("nativeTool", name=name, promptId=self.prompt_id, status=output.get("status"), revision=output.get("revision"), previewId=output.get("previewId"), committed=output.get("committed"))
                except ClientError as error:
                    output = {"error": str(error)}
            if self.harness:
                # A cancelled/expired native job or artist prompt must not
                # launch another model round, even after a tool error.
                if session.job is not None:
                    raise ClientError("Native preview did not finish; cancelling this request.")
                current=session.mailbox("poll",timeout=8)
                if current.get("status")!="accepted" or current.get("promptId")!=self.prompt_id:
                    raise ClientError("The artist cancelled this request.")
            encoded = json.dumps(output, separators=(",", ":"))
            if len(encoded.encode()) > 24 * 1024:
                encoded = '{"error":"Result too large; request a narrower native inspection."}'
            row={"role":"tool","tool_name":fn.get("name",""),"content":encoded}
            if self.harness and self.harness.last_images and self.vision:
                images=[{"mimeType":v.get("mimeType"),"dataBase64":v.get("data")} for v in self.harness.last_images]
                try: row["images"]=validated_attachments(images)
                except ClientError:
                    row["content"] += "\nNative render image exceeded the local model vision bound. Request a smaller explicit native sample; this output was not visually inspected."
            self.messages.append(row)
        self.start()


    def cleanup(self):
        self.cancel()
        return self.harness.cleanup() if self.harness else True

def validated_attachments(rows):
    if not isinstance(rows,list) or len(rows)>4: raise ClientError("Too many image attachments.")
    total=0
    result=[]
    for row in rows:
        data=row.get("dataBase64","")
        if not isinstance(data,str) or len(data)>6*1024*1024: raise ClientError("Image exceeds the local model limit.")
        try: raw=base64.b64decode(data,validate=True)
        except (ValueError,TypeError): raise ClientError("Invalid native image attachment.")
        mime=row.get("mimeType")
        if not ((mime=="image/png" and raw.startswith(b"\x89PNG\r\n\x1a\n")) or (mime=="image/jpeg" and raw.startswith(b"\xff\xd8\xff"))):
            raise ClientError("Unsupported native image format.")
        total+=len(raw)
        if len(raw)>4*1024*1024 or total>8*1024*1024: raise ClientError("Image exceeds the local model limit.")
        result.append(data)
    return result

def run(session, model, authoring=False, vision=False):
    active = None
    seen = set()
    ready = False
    catalog = {row["name"]: row for row in session.catalog if row["name"] in READ_ONLY}
    try:
        while True:
            state = session.mailbox("poll", timeout=8)
            if state.get("status") == "waiting":
                if active:
                    active.cleanup()
                    event("cancelled", promptId=active.prompt_id)
                    active = None
                    if session.job is not None:
                        raise ClientError("A native preview was cancelled. Reconnect to continue.")
                if not ready:
                    event("ready", model=model["tag"], nativeAuthoring=authoring, vision=vision)
                    ready = True
            elif state.get("status") == "accepted":
                if state.get("sessionId") != session.owner:
                    raise ClientError("The project connection changed.")
                prompt_id = state["promptId"]
                uuid.UUID(prompt_id)
                if active and active.prompt_id != prompt_id:
                    active.cleanup()
                    event("cancelled", promptId=active.prompt_id)
                    active = None
                if active is None and prompt_id not in seen:
                    if len(seen) >= 4096:
                        raise ClientError("Reconnect to clear completed prompt IDs.")
                    seen.add(prompt_id)
                    try:
                        active = LocalTurn(model,state,catalog,session,authoring,vision)
                    except (ClientError,ValueError,OSError,KeyError) as error:
                        session.mailbox("reply",promptId=prompt_id,text=str(error)[:1200])
                        event("modelFailed",promptId=prompt_id)
                        continue
                    event("modelStarted", promptId=prompt_id)
                if active:
                    if time.monotonic() - active.started > (420 if authoring else 180):
                        raise ClientError("The local assistant timed out.")
                    try:
                        message = active.result()
                        if message is not None:
                            # Reconfirm owner scope and cancellation before any model-driven
                            # native tool or reply; native authorization remains authoritative.
                            current = session.mailbox("poll", timeout=8)
                            if current.get("status") != "accepted" or current.get("promptId") != prompt_id:
                                active.cleanup()
                                event("cancelled", promptId=prompt_id)
                                active = None
                            elif message.get("tool_calls"):
                                active.tools_response(message, session)
                            else:
                                text = message.get("content", "").strip()
                                if not text or len(text) > MAX_REPLY:
                                    raise ClientError("The local assistant returned an invalid reply.")
                                if active.harness and active.harness.authoring:
                                    if active.harness.owned is not None:
                                        discarded=active.cleanup()
                                        prefix=("Uncommitted native scratch discarded. " if discarded else "Uncommitted native scratch remains; inspect or discard it before retrying. ")
                                        text=(prefix+text)[:MAX_REPLY]
                                    if active.harness.saved:
                                        text=("Native authorized save confirmed. "+text)[:MAX_REPLY]
                                    if not active.harness.committed and not active.harness.history_changed and not active.harness.saved:
                                        text=("No native edit was committed. "+text)[:MAX_REPLY]
                                session.mailbox("reply", promptId=prompt_id, text=text)
                                event("replied", promptId=prompt_id)
                                active = None
                    except (ClientError, ValueError, OSError, KeyError) as error:
                        discarded=active.cleanup()
                        active = None
                        current = session.mailbox("poll", timeout=8)
                        if current.get("status") == "accepted" and current.get("promptId") == prompt_id:
                            session.mailbox("reply", promptId=prompt_id,
                                text=("Local assistant could not complete this request. " + (str(error)[:500] if isinstance(error,ClientError) else "Invalid local model response.") + ("" if discarded else " An uncommitted scratch may remain.")))
                            event("modelFailed", promptId=prompt_id)
            else:
                raise ClientError("The connection is no longer available.")
            time.sleep(POLL)
    finally:
        if active:
            active.cleanup()
        session.close()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--app", required=True)
    p.add_argument("--connection", required=True)
    p.add_argument("--model", required=True)
    p.add_argument("--allow-edits",action="store_true")
    vision_mode=p.add_mutually_exclusive_group()
    vision_mode.add_argument("--vision",action="store_true",help="Require genuine local synthetic image recognition.")
    vision_mode.add_argument("--vision-if-available",action="store_true",help="Probe advertised local vision; explicitly enroll text-only if it fails.")
    a = p.parse_args()
    signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
    try:
        model=admission(a.model)
        event("probing",model=a.model)
        # Genuine synthetic capabilities are tested independently, before
        # registering or supplying any artist/project context to the model.
        from local_model_admission import loopback
        nonce,payload=probe_payload(model)
        if model["keepAlive"] is not None: payload["keep_alive"]=model["keepAlive"]
        if not verify_tool_probe(loopback("/api/chat",payload,timeout=90),nonce,a.model):
            raise ClientError("Selected local model did not pass the native tool-call handshake.")
        vision=False
        if (a.vision or a.vision_if_available) and model["visionAdvertised"]:
            event("visionProbe",model=a.model)
            order=[True,False]; random.shuffle(order)
            vision=True
            try:
                for red in order:
                    payload=vision_payload(model,red)
                    if model["keepAlive"] is not None: payload["keep_alive"]=model["keepAlive"]
                    if not verify_vision_probe(loopback("/api/chat",payload,timeout=45),red,a.model):
                        vision=False; break
            except (ClientError,OSError,ValueError,subprocess.SubprocessError):
                vision=False
        event("enrolled",model=a.model,toolCalling=True,vision=vision)
        if a.vision and not vision:
            raise ClientError("Selected local model did not pass the image recognition handshake.")
        session=NativeSession(a.app,a.connection,compact=True,history=True,detailed_errors=True,vision=vision)
        if a.allow_edits:
            c=session.tool("aetherflow.session",{},timeout=8)
            if not c.get("boundedCommitAuthorized") or "creative.edit" not in session.allowed:
                session.close()
                raise ClientError("This project connection is not authorized for creative editing.")
        run(session,model,a.allow_edits,vision)
    except KeyboardInterrupt:
        return 0
    except (ClientError, OSError, ValueError, KeyError, subprocess.SubprocessError) as error:
        event("closed", reason=str(error)[:400] if isinstance(error,ClientError) else "Unable to continue the local assistant connection.")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
