"""Native creative agent boundary: exact live IDs stay in the host, model chooses operations."""
import json
import copy
import time
from external_assistant_client import ClientError

MAX_TOOL_RESULT=24*1024
MAX_REPEAT=2
CONTROL_NAMES={"aetherflow.session","aetherflow.capabilities","aetherflow.render","aetherflow.renderJob","aetherflow.transaction","aetherflow.importAuthorizedImages","aetherflow.importGeneratedImages","aetherflow.export","aetherflow.compareReference"}
MODEL_TOOLS=[
 {"type":"function","function":{"name":"discover_native","description":"List authorized native capability names, optionally filter by words. Request one exact name for the native input contract.","parameters":{"type":"object","properties":{"query":{"type":"string"},"name":{"type":"string"}},"additionalProperties":False}}},
 {"type":"function","function":{"name":"creative_contract","description":"List native editable operation kinds, or select one exact kind and workflow actions/nodes to retrieve its real schema. Never guess fields.","parameters":{"type":"object","properties":{"kind":{"type":"string"},"workflowActions":{"type":"array","items":{"type":"string"},"maxItems":4},"workflowNodeKinds":{"type":"array","items":{"type":"string"},"maxItems":4}},"additionalProperties":False}}},
 {"type":"function","function":{"name":"native_call","description":"Call a discovered native capability. Provide its inner arguments only. The host supplies authenticated current session, revision and owned scratch ID. creative.edit expects operation and optionally compositionId. Render and transaction use their own exact top-level fields within arguments.","parameters":{"type":"object","properties":{"name":{"type":"string"},"arguments":{"type":"object"}},"required":["name","arguments"],"additionalProperties":False}}},
]
GUIDANCE=("You create native editable AetherFlow work, not code or file edits. Use discover_native to inspect the project and learn contracts. "
"Use creative_contract to discover the exact native operation kind you need, one at a time. For geometry/placement questions use native independent inspection mode layout at Quarter (actual neutral geometry, not shaded colors). For isolated editable 2D text use inspection mode layers with exact known layer IDs at Quarter. For actual color, lighting or material comparison use native inspection mode full with explicit original composition-pixel region at divisor1. It is not commit evidence. This avoids full-frame shading; if unsupported, report the refusal instead of silently falling back. For attached reference comparison discover aetherflow.compareReference after actual full-frame or native Full-mode ROI render; select currentRect in returned image pixels. Use composition.inspect visionCandidates for spatial candidates, not pixel or light attribution. Call native_call with only capability arguments, never sessionId, expectedRevision, previewId or jobId. "
"Creative operations prepare a reversible scratch; inspect it and render exact preview (use aetherflow.render, frames array of actual frame indices), then discover and run native design.diagnostics, and explicitly request native commit if the user requested an edit and evidence passes. "
"Each operation uses catalog names/typed parameters. For effects use effects.inspect with a narrow query or exact kind; never dump all effects. For fonts host will return a bounded page. "
"Save only on explicit artist request, after committing/discarding scratch and when native saveAuthorized is true; never choose a path. Never claim a successful edit or save unless the exact native receipt confirms it; report partial work/failure honestly. Do not make up IDs, effects, parameter values or render proof.")

class CreativeHarness:
    def __init__(self,session,prompt_id,authoring=True):
        self.session=session
        self.authoring=authoring
        self.prompt_id=prompt_id
        self.catalog={r["name"]:r for r in session.catalog if r["name"]!="aetherflow.assistantMessages" and (authoring or r.get("annotations",{}).get("readOnlyHint") is True)}
        if authoring and ("creative.edit" not in self.catalog or "creative.operations" not in self.catalog):
            raise ClientError("No authorized native creative tools.")
        self.base=self.context()
        if authoring and self.base.get("boundedCommitAuthorized") is not True:
            raise ClientError("This project has no authorized creative commit.")
        if self.base.get("pendingPreviewId") is not None:
            raise ClientError("Finish the existing owner preview before automatic authoring.")
        self.owned=None
        self.last_job_id=None
        self.failures={}
        self.selected=set()
        self.discovered=set()
        self.last_images=[]
        self.committed=False
        self.saved=False
        self.history_changed=False

    def context(self):
        c=self.session.tool("aetherflow.session",{},timeout=8)
        if c.get("sessionId")!=self.session.owner or not c.get("liveEditor"):
            raise ClientError("The authorized project connection changed.")
        return c

    def confirm_prompt(self):
        state=self.session.mailbox("poll",timeout=8)
        if state.get("status")!="accepted" or state.get("promptId")!=self.prompt_id:
            raise ClientError("The artist cancelled this request.")

    def current(self):
        self.confirm_prompt()
        c=self.context()
        if c.get("documentId")!=self.base.get("documentId") or c.get("revision")!=self.base.get("revision") or c.get("pendingPreviewId")!=self.owned:
            raise ClientError("The owner project or preview changed. Stop and reconnect before editing.")
        return c

    def envelope(self,c,a):
        result={"sessionId":c["sessionId"],"expectedRevision":c["revision"],"arguments":a}
        if self.owned is not None: result["previewId"]=self.owned
        return result

    def discover(self,a):
        name=a.get("name")
        if name:
            if name not in self.catalog: return {"error":"Unknown or unauthorized native capability. List available names."}
            self.discovered.add(name)
            schema=self.catalog[name]
            if name in CONTROL_NAMES:
                value={k:copy.deepcopy(v) for k,v in schema.items() if k in ("name","description","inputSchema")}
                contract=value.get("inputSchema",{})
                for field in ("sessionId","expectedRevision","previewId","jobId"):
                    contract.get("properties",{}).pop(field,None)
                    if field in contract.get("required",[]): contract["required"].remove(field)
                return value
            if name=="creative.edit":
                return {"name":name,"guidance":"Use creative_contract for one exact operation kind; arguments contains operation and optional active compositionId."}
            result=self.session.tool("aetherflow.capabilities",{"name":name},timeout=10)
            return result
        query=a.get("query","").lower().strip()
        if not isinstance(query,str) or len(query)>128: return {"error":"Use a short search."}
        words=query.split()
        rows=[r for r in self.catalog.values() if all(w in (r["name"]+" "+r.get("description","")).lower() for w in words)]
        return {"matches":[{"name":r["name"],"description":r.get("description","")[:180]} for r in rows[:24]],"count":len(rows),"truncated":len(rows)>24,"guidance":"Refine query or request one exact name. Native authoring uses creative_contract."}

    def contracts(self,c,a):
        if not self.authoring:
            return {"error":"This local connection is inspection-only."}
        kind=a.get("kind")
        args={"kinds":[kind] if kind else []}
        for field in ("workflowActions","workflowNodeKinds"):
            if field in a: args[field]=a[field]
        v=self.session.tool("creative.operations",self.envelope(c,args),timeout=10)
        self.selected.update(v.get("selectedKinds",[]))
        return v

    def call(self,kind,a):
        self.last_images=[]
        if not isinstance(a,dict): return {"error":"Tool arguments must be an object."}
        key=json.dumps([kind,a],sort_keys=True,separators=(",",":"))
        if self.failures.get(key,0)>=MAX_REPEAT:
            return {"error":"This exact invalid request already failed twice. Inspect the correct native contract and change it, or report the failure."}
        try:
            c=self.current()
            if kind=="discover_native": result=self.discover(a)
            elif kind=="creative_contract": result=self.contracts(c,a)
            elif kind=="native_call": result=self.invoke(c,a)
            else: result={"error":"Unknown harness tool."}
        except (ClientError,ValueError,TypeError,KeyError) as error:
            result={"error":str(error)[:1200],"repair":"Inspect the exact authorized contract and change the rejected fields. Native state is unchanged unless a receipt confirms otherwise."}
        if result.get("error"): self.failures[key]=self.failures.get(key,0)+1
        if len(json.dumps(result,separators=(",",":")).encode())>MAX_TOOL_RESULT:
            return {"error":"Result exceeds the bounded model context. Select one narrower query, layer, effect or operation."}
        return result

    def invoke(self,c,request):
        name=request.get("name")
        a=request.get("arguments")
        if name not in self.catalog or not isinstance(a,dict):
            return {"error":"Choose an exact authorized native capability and object arguments."}
        if any(k in a for k in ("sessionId","expectedRevision","previewId","jobId")):
            return {"error":"Remove sessionId, expectedRevision, previewId and jobId. The host supplies current authenticated IDs."}
        if name not in self.discovered and name not in ("creative.edit","aetherflow.session"):
            return {"error":"Discover the exact native capability before calling it."}
        if name=="creative.edit":
            if not self.authoring: return {"error":"This local connection is inspection-only."}
            op=a.get("operation",{})
            if not isinstance(op,dict) or op.get("kind") not in self.selected:
                return {"error":"Discover the exact operation kind with creative_contract before authoring."}
            if op.get("kind")=="batch":
                # Batches may contain only selected actual native operation kinds.
                if any(not isinstance(v,dict) or v.get("kind") not in self.selected for v in op.get("operations",[])):
                    return {"error":"Discover each batch operation kind first."}
            a=dict(a)
            a.setdefault("compositionId",c["activeCompositionId"])
        if name=="effects.inspect" and not (a.get("kind") or a.get("query")):
            return {"error":"Provide a narrow effect query or exact kind; full effect catalog is too large."}
        if name=="aetherflow.session": return c
        if name=="aetherflow.capabilities": return self.discover(a)
        if name=="aetherflow.renderJob": return {"error":"Native render jobs are polled by the host. Call aetherflow.render."}
        if name=="aetherflow.transaction":
            if not self.authoring: return {"error":"This local connection is inspection-only."}
            action=a.get("action")
            if action not in ("commit","discard","undo","redo","save"):
                return {"error":"Automatic creative mode supports commit/discard, authorized task Undo/Redo and explicitly requested host-selected save only."}
            if action=="save" and (self.owned is not None or c.get("saveAuthorized") is not True or set(a)!={"action"}):
                return {"error":"Save requires no pending scratch and an owner-authorized output; supply only action:'save', never a path."}
            if action in ("commit","discard") and self.owned is None:
                return {"error":"No owned scratch preview exists."}
            fields={"sessionId":c["sessionId"],"expectedRevision":c["revision"],**a}
            if self.owned is not None: fields["previewId"]=self.owned
            result=self.session.tool(name,fields,timeout=30)
            self.owned=None
            self.base=self.context()
            if action=="commit" and result.get("committed") is True: self.committed=True
            if action=="save" and result.get("saved") is True: self.saved=True
            if action in ("undo","redo") and result.get("revision")==self.base.get("revision") and result["revision"]!=c["revision"]: self.history_changed=True
            return result
        if name=="aetherflow.render":
            fields={"sessionId":c["sessionId"],"expectedRevision":c["revision"],**a}
            fields.setdefault("compositionId",c["activeCompositionId"])
            if self.owned is not None: fields["previewId"]=self.owned
            v=self.session.tool(name,fields,timeout=10)
            self.last_job_id=None
            started_job=v.get("jobId")
            deadline=time.monotonic()+120
            while self.session.job is not None:
                # Native MCP intentionally refuses any non-job request while
                # render is in flight. Poll only the exact owner-issued job.
                # Reconfirm prompt immediately after completion before any
                # edit/reply, including after cancellation or revocation.
                if time.monotonic()>deadline:
                    self.session.tool("aetherflow.renderJob",{"jobId":self.session.job,"action":"cancel"},timeout=5)
                    raise ClientError("Native preview exceeded its deadline.")
                time.sleep(.2)
                v=self.session.tool("aetherflow.renderJob",{"jobId":self.session.job,"action":"poll"},timeout=8)
            images=list(self.session.last_content)
            self.confirm_prompt()
            self.last_images=images
            if v.get("status")=="complete" and v.get("jobId")==started_job:
                self.last_job_id=started_job
            return v
        if name=="aetherflow.compareReference":
            if self.last_job_id is None:
                return {"error":"Render an actual full-frame or native Full-mode ROI sample first; the host retains its exact job identity."}
            v=self.session.tool(name,{"jobId":self.last_job_id,**a},timeout=15)
            self.last_images=list(self.session.last_content)
            return v
        if name in CONTROL_NAMES:
            # Import/export use explicit host grants, but auto authoring has
            # no separate file/import workflow. Never invent opaque import IDs.
            return {"error":"This control is outside automatic creative authoring."}
        font_query=None
        if name=="fonts.inspect":
            a=dict(a)
            font_query=a.pop("fontQuery",None)
            if font_query is not None and (not isinstance(font_query,str) or len(font_query)>128):
                return {"error":"Use a short fontQuery."}
        v=self.session.tool(name,self.envelope(c,a),timeout=30)
        fresh=self.context()
        if fresh.get("revision")!=c["revision"]:
            # A direct native mutation outside scratch was scoped by owner;
            # don't silently absorb unrelated concurrent revisions.
            raise ClientError("Owner revision changed outside the scratch transaction.")
        new=fresh.get("pendingPreviewId")
        if new!=self.owned:
            if not isinstance(new,int) or v.get("previewId")!=new:
                raise ClientError("Native scratch ownership changed without matching receipt.")
            self.owned=new
        if name=="fonts.inspect" and isinstance(v.get("fonts"),list):
            fonts=v["fonts"]
            if font_query:
                fonts=[f for f in fonts if font_query.lower() in (str(f.get("id",""))+" "+str(f.get("fileName",""))).lower()]
            v={**v,"fonts":fonts[:20],"fontCount":len(fonts),"truncated":len(fonts)>20,"guidance":"Use host fontQuery to search exact available native font IDs."}
        return v

    def cleanup(self):
        # Only discard the exact scratch this turn actually created, never
        # owner/another client's preview or a newer revision.
        if self.owned is None: return True
        discarded=False
        try:
            if self.session.job is not None:
                self.session.tool("aetherflow.renderJob",{"jobId":self.session.job,"action":"cancel"},timeout=3)
                deadline=time.monotonic()+3
                while self.session.job is not None and time.monotonic()<deadline:
                    self.session.tool("aetherflow.renderJob",{"jobId":self.session.job,"action":"poll"},timeout=3)
            c=self.context()
            if self.session.job is None and c.get("documentId")==self.base.get("documentId") and c.get("revision")==self.base.get("revision") and c.get("pendingPreviewId")==self.owned:
                receipt=self.session.tool("aetherflow.transaction",{"sessionId":c["sessionId"],"expectedRevision":c["revision"],"previewId":self.owned,"action":"discard"},timeout=5)
                discarded=receipt.get("discarded") is True and self.context().get("pendingPreviewId") is None
        except (ClientError, OSError, ValueError, KeyError):
            pass
        self.owned=None
        return discarded
