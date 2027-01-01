"""Terminal event-loop regression; no network, model, native edit or UI."""
import contextlib, io, json, unittest
from unittest.mock import patch
import external_assistant_client as adapter

class AcceptedSession:
    owner=17
    job=None
    def __init__(self,history):
        self.history_supported=history
        self.closed=False
    def mailbox(self,action):
        assert action=="poll"
        result={"status":"accepted","new":True,"promptId":"p","text":"New artist request","sessionId":17,"compositionId":"c","originRevision":0,"currentRevision":0}
        if self.history_supported:
            result["conversationHistory"]=[{"role":"user","text":"Prior question"},{"role":"assistant","text":"Prior answer"}]
        return result
    def close(self): self.closed=True

class PromptEventTests(unittest.TestCase):
    def test_real_free_function_emits_context_only_for_opted_in_session(self):
        for support in (False,True):
            with self.subTest(support=support):
                session=AcceptedSession(support)
                out=io.StringIO()
                with contextlib.redirect_stdout(out), patch.object(adapter.select,"select",return_value=([adapter.sys.stdin],[],[])), patch.object(adapter.os,"read",return_value=b'{"action":"stop"}\n'):
                    adapter.run(session,True)
                events=[json.loads(v) for v in out.getvalue().splitlines()]
                self.assertEqual([x["event"] for x in events],["prompt","closed"])
                self.assertEqual(events[0]["text"],"New artist request")
                self.assertEqual("conversationHistory" in events[0],support)
                if support:
                    self.assertEqual(events[0]["conversationHistory"],[{"role":"user","text":"Prior question"},{"role":"assistant","text":"Prior answer"}])
                self.assertTrue(session.closed)
if __name__=="__main__": unittest.main()
