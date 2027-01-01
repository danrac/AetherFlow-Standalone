"""Trusted worker loaded by host via Python -c; never imported from user code."""
import ast, json, sys, resource, operator, math, re
MAX_CODE=16384
MAX_VALUE=32768
MAX_CALLS=32
# Deliberately a Python subset, not an arbitrary interpreter. No imports,
# attributes, dunders, exceptions, classes, comprehensions, or dynamic execution.
ALLOWED=(ast.Module,ast.Expr,ast.Assign,ast.AugAssign,ast.Name,ast.Load,ast.Store,
         ast.Constant,ast.Dict,ast.List,ast.Tuple,ast.Subscript,ast.Slice,ast.Index,
         ast.If,ast.For,ast.Break,ast.Continue,ast.Pass,ast.BinOp,ast.UnaryOp,
         ast.BoolOp,ast.Compare,ast.IfExp,ast.Call,ast.keyword,ast.JoinedStr,ast.FormattedValue,ast.Add,ast.Sub,
         ast.Mult,ast.Div,ast.FloorDiv,ast.Mod,ast.UAdd,ast.USub,ast.Not,
         ast.And,ast.Or,ast.Eq,ast.NotEq,ast.Lt,ast.LtE,ast.Gt,ast.GtE,ast.In,ast.NotIn)
SAFE_FUNCS={"call","emit","print","range","len","min","max","sum","abs","round","int","float","str","bool","list","dict","tuple","enumerate","zip","sorted"}
def compact(v):
    out=[]; used=0
    for part in json.JSONEncoder(ensure_ascii=True,allow_nan=False,separators=(",",":")).iterencode(v):
        used+=len(part)
        if used>MAX_VALUE:raise ValueError("value budget exceeded")
        out.append(part)
    return "".join(out)
def send(v):
    print(compact(v),flush=True)
def recv():
    s=sys.stdin.readline(MAX_VALUE+1)
    if not s or len(s)>MAX_VALUE: raise ValueError("broker reply exceeded budget")
    return json.loads(s)
def validate(source):
    if not isinstance(source,str) or len(source.encode())>MAX_CODE: raise ValueError("source budget exceeded")
    tree=ast.parse(source,mode="exec")
    nodes=list(ast.walk(tree))
    if len(nodes)>3000:raise ValueError("AST budget exceeded")
    for n in nodes:
        if not isinstance(n,ALLOWED): raise ValueError("unsupported syntax: "+type(n).__name__)
        if isinstance(n,ast.Name):
            if n.id.startswith("_") or n.id in SAFE_FUNCS and isinstance(n.ctx,ast.Store): raise ValueError("reserved name")
        if isinstance(n,ast.Call):
            if not isinstance(n.func,ast.Name) or n.func.id not in SAFE_FUNCS: raise ValueError("only named safe functions may be called (call, emit, print, range, and the listed basic builtins); no dynamic functions or methods")
            if any(k.arg is None for k in n.keywords): raise ValueError("keyword expansion denied")
        if isinstance(n,ast.AugAssign) and not isinstance(n.target,ast.Name):raise ValueError("augmented assignment supports plain variable names only")
        if isinstance(n,ast.FormattedValue):
            if n.conversion not in (-1,115):raise ValueError("f-string conversions support only default or !s")
            if n.format_spec is not None and (not isinstance(n.format_spec,ast.JoinedStr) or any(not isinstance(v,ast.Constant) or not isinstance(v.value,str) for v in n.format_spec.values)):
                raise ValueError("dynamic f-string format fields are not supported")
        if isinstance(n,ast.Constant) and (isinstance(n.value,(bytes,complex)) or n.value is Ellipsis): raise ValueError("unsupported constant")
        if isinstance(n,ast.Constant) and type(n.value) in (int,float) and (abs(n.value)>10**9 or not math.isfinite(n.value)):raise ValueError("numeric literal budget exceeded")
    return ast.fix_missing_locations(Arithmetic().visit(tree))
OPS={"Add":operator.add,"Sub":operator.sub,"Mult":operator.mul,"Div":operator.truediv,"FloorDiv":operator.floordiv,"Mod":operator.mod}
class Arithmetic(ast.NodeTransformer):
    def visit_AugAssign(self,node):
        # Only plain variable targets admitted by the validator. Rewritten to
        # the same guarded arithmetic path as all other sequence operations.
        left=ast.Name(id=node.target.id,ctx=ast.Load())
        op=ast.Call(func=ast.Name(id="_bounded",ctx=ast.Load()),
                    args=[ast.Constant(type(node.op).__name__),left,self.visit(node.value)],keywords=[])
        return ast.copy_location(ast.Assign(targets=[node.target],value=op),node)
    def visit_JoinedStr(self,node):
        # Do not execute Python's general __format__ dispatch. Each expression
        # is formatted by a host-owned scalar-only function, then joined by
        # the allocation-bounded arithmetic path.
        result=ast.Constant("")
        for part in node.values:
            if isinstance(part,ast.FormattedValue):
                spec="" if part.format_spec is None else "".join(v.value for v in part.format_spec.values)
                part=ast.Call(func=ast.Name(id="_format_scalar",ctx=ast.Load()),
                    args=[self.visit(part.value),ast.Constant(part.conversion),ast.Constant(spec)],keywords=[])
            elif not isinstance(part,ast.Constant) or not isinstance(part.value,str):
                raise ValueError("unsupported f-string segment")
            result=ast.Call(func=ast.Name(id="_bounded",ctx=ast.Load()),args=[ast.Constant("Add"),result,part],keywords=[])
        return ast.copy_location(result,node)
    def visit_BinOp(self,node):
        return ast.copy_location(ast.Call(func=ast.Name(id="_bounded",ctx=ast.Load()),args=[ast.Constant(type(node.op).__name__),self.visit(node.left),self.visit(node.right)],keywords=[]),node)
def bounded(op,a,b):
    if op=="Mult":
        for v,n in ((a,b),(b,a)):
            if isinstance(v,(str,list,tuple)) and type(n) is int and len(v)*max(n,0)>8192:raise ValueError("sequence allocation budget exceeded")
    if op=="Add" and isinstance(a,(str,list,tuple)) and isinstance(b,type(a)) and len(a)+len(b)>8192:raise ValueError("sequence allocation budget exceeded")
    if op=="Mod" and isinstance(a,str):raise ValueError("string formatting operator denied; use str and concatenation")
    v=OPS[op](a,b)
    if type(v) in (float,int) and (abs(v)>10**12 or not math.isfinite(v)):raise ValueError("numeric result budget exceeded")
    return v
def format_scalar(value,conversion,spec):
    if type(value) not in (str,int,float,bool,type(None)):raise ValueError("f-strings accept only scalar values")
    if conversion==115:value=str(value)
    if not spec:
        v=str(value)
    else:
        # Small integer or decimal numeric formats only; no dynamic width,
        # attributes, indexing, custom __format__, locale or huge precision.
        if type(value) not in (int,float) or not re.fullmatch(r"0?[1-9]?[0-9]?(?:\.[0-6])?[df]",spec):
            raise ValueError("unsupported f-string format; use scalar interpolation, bounded d or .0f through .6f")
        width=(spec.split(".")[0][:-1] if "." not in spec else spec.split(".")[0])
        if width and int(width)>32:raise ValueError("f-string width budget exceeded")
        if spec.endswith("d") and type(value) is not int:raise ValueError("integer f-string format requires integer")
        v=format(value,spec)
    if len(v)>8192:raise ValueError("formatted string budget exceeded")
    return v
def run():
    resource.setrlimit(resource.RLIMIT_CPU,(3,3))
    resource.setrlimit(resource.RLIMIT_FSIZE,(0,0))
    resource.setrlimit(resource.RLIMIT_NOFILE,(16,16))
    resource.setrlimit(resource.RLIMIT_CORE,(0,0))
    # RLIMIT_AS unreliable for macOS shared regions; hard RSS is monitored by parent.
    source=recv()["code"]
    calls=0
    def call(name,args=None):
        nonlocal calls
        calls+=1
        if calls>MAX_CALLS: raise ValueError("operation budget exceeded")
        if not isinstance(name,str) or not isinstance(args or {},dict): raise ValueError("call requires name and object")
        send({"type":"call","name":name,"arguments":args or {}})
        reply=recv()
        if not reply.get("ok"): raise ValueError("native call refused: "+str(reply.get("error","unknown"))[:1000])
        return reply["value"]
    def emit(value): send({"type":"emit","value":value})
    def print_log(*values,sep=" ",end="\n"):
        # This is not the interpreter's stdout print: only a bounded log
        # record is returned through the broker. No file/flush support.
        if type(sep) is not str or type(end) is not str or len(sep)>32 or len(end)>32 or len(values)>32:
            raise ValueError("print log argument budget exceeded")
        if any(type(v) not in (str,int,float,bool,type(None),dict,list,tuple) for v in values):
            raise ValueError("print log accepts scalar or JSON values")
        parts=[]; length=len(end)+max(0,len(values)-1)*len(sep)
        for v in values:
            item=str(v) if type(v) in (str,int,float,bool,type(None)) else compact(v)
            length+=len(item)
            if length>8192:raise ValueError("print log output budget exceeded")
            parts.append(item)
        emit({"log":sep.join(parts)+end})
    def bounded_range(*args):
        r=range(*args)
        if len(r)>1024: raise ValueError("range too large")
        return r
    builtin={name:__builtins__[name] if isinstance(__builtins__,dict) else getattr(__builtins__,name) for name in SAFE_FUNCS-{"call","emit","print","range"}}
    env={"__builtins__":{},**builtin,"call":call,"emit":emit,"range":bounded_range,"print":print_log,"_bounded":bounded,"_format_scalar":format_scalar}
    exec(compile(validate(source),"<creative-script>","exec"),env,env)
    send({"type":"done","calls":calls})
try: run()
except Exception as e: send({"type":"error","error":str(e)[:1500]})
