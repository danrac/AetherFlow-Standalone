"""Model-free bounded worker acceptance in the actual macOS standalone runtime."""
import json,os,pathlib,subprocess,sys,unittest
BASE=pathlib.Path(__file__).resolve().parents[1]
ROOT=pathlib.Path(os.environ["AF_TEST_BUNDLED_PYTHON_ROOT"]).resolve()
PYTHON=ROOT/"bin/python3"
WORKER=(BASE/"src/capabilities/dispatch/creative_python_worker.py").read_text()
q=json.dumps
POLICY=f'''(version 1)(allow default)(deny network*)(deny file-write*)(deny process-fork)
(deny file-read-data (require-all (subpath "/Users") (require-not (subpath {q(str(ROOT))}))) (require-all (subpath "/Volumes") (require-not (subpath {q(str(ROOT))}))) (subpath "/private/tmp") (subpath "/private/var/folders") (subpath "/private/var/root") (subpath "/private/etc") (subpath "/Library/Keychains"))
(deny process-exec (require-not (literal {q(str(PYTHON))})))'''
def run(code,broker=None):
    cmd=["/usr/bin/sandbox-exec","-p",POLICY,str(PYTHON),"-I","-S","-B","-c",WORKER]
    if broker is None:
        r=subprocess.run(cmd,env={"PATH":"/usr/bin:/bin","LANG":"C"},cwd="/",input=json.dumps({"code":code})+"\n",capture_output=True,text=True,timeout=8)
        assert r.returncode==0,r.stderr
        return [json.loads(line) for line in r.stdout.splitlines()]
    p=subprocess.Popen(cmd,env={"PATH":"/usr/bin:/bin","LANG":"C"},cwd="/",stdin=subprocess.PIPE,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True)
    try:
        p.stdin.write(json.dumps({"code":code})+"\n");p.stdin.flush()
        out=[]
        for l in p.stdout:
            v=json.loads(l);out.append(v)
            if v["type"]=="call":
                p.stdin.write(json.dumps(broker(v))+"\n");p.stdin.flush()
        assert p.wait(timeout=3)==0,p.stderr.read()
        return out
    finally:
        if p.poll() is None:p.kill();p.wait(timeout=3)
        p.stdin.close();p.stdout.close();p.stderr.close()
class TestWorker(unittest.TestCase):
    def test_common_bounded_python(self):
        code='''ids=[]
for i in range(3):
    ids += [f"accent-{i+1:02d}"]
print("IDs", ids, sep=" | ", end="!")
print(f"Opacity {0.125:.2f}",f"{True!s}")
emit(ids)
'''
        out=run(code)
        self.assertEqual(out,[{"type":"emit","value":{"log":'IDs | ["accent-01","accent-02","accent-03"]!'}},{"type":"emit","value":{"log":"Opacity 0.12 True\n"}},{"type":"emit","value":["accent-01","accent-02","accent-03"]},{"type":"done","calls":0}])
    def test_native_payload_no_coercion(self):
        # Broker intentionally rejects the wrong color range. The worker must
        # neither rewrite native operation names nor normalize byte colors.
        code='''i=2
call("creative.edit",{"compositionId":"comp-001","operation":{"kind":"shape","id":f"a-{i}","color":[100,149,237,255]}})'''
        def reject(v):
            self.assertEqual(v["arguments"]["operation"]["id"],"a-2")
            self.assertEqual(v["arguments"]["operation"]["color"],[100,149,237,255])
            return {"ok":False,"error":"Native linear color range rejected"}
        out=run(code,reject)
        self.assertEqual(out[0]["type"],"call")
        self.assertEqual(out[-1]["type"],"error")
        self.assertIn("Native linear color range rejected",out[-1]["error"])
    def test_hostile_syntax(self):
        bad=[
            'import os',
            'open("/etc/passwd")',
            'eval("1+1")',
            'emit(f"{().__class__}")',
            'emit(f"{call}")',
            'emit(f"{1:{1000000000}d}")',
            'emit(f"{1:999999999d}")',
            'emit(f"{1:.9f}")',
            'emit(f"{1!r}")',
            'print("x",file="/tmp/bad")',
            'print("x",flush=True)',
            'print("x"*1000000000)',
            'x=[1]\nx[0]+=1',
            'x=[0]\nx *= 1000000000',
            '_format_scalar("x",-1,"")',
            'print(sep="x"*1000000000)',
        ]
        for code in bad:
            with self.subTest(code=code):
                out=run(code);self.assertEqual(out[-1]["type"],"error",out)
                self.assertFalse(any(v["type"]=="call" for v in out))
    def test_print_output_limit(self):
        out=run('print("x"*8192)')
        self.assertEqual(out[-1]["type"],"error")
        self.assertIn("output budget",out[-1]["error"])
if __name__=="__main__":unittest.main(verbosity=2)
