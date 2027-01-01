"""Sealed Rust unit-test child only. Never contacts Ollama or any service."""
import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import agent_qwen
import storyboard_prompt


def inert_provider(prompt, instructions, schema, *_args, **_kwargs):
    context = json.loads(prompt)
    if "oneOf" in schema:
        direct = next(branch for branch in schema["oneOf"]
                      if branch["properties"]["kind"]["const"] == "projectEdit")
        assert direct["properties"]["directAffordance"]["enum"] == ["newSolidLayers", "unsupportedDirect"]
        assert "directBatch" not in direct["properties"]
        assert "Never include a batch or author any layer data" in instructions
        assert context["boundReferences"]["directBatchContext"]["layers"] == []
        return {"kind":"projectEdit","goal":"Only a synthetic native motion wire replay",
                "directAffordance":"newSolidLayers"}, {"inertTransportReplay":True}
    assert set(schema["properties"]) == {"solids"}
    assert "No layer IDs or tool calls" in instructions and context["canvas"]["layers"] == []
    return {"solids":[{"name":"Wire Fixture","width":182,"height":106,"centered":True,"x":0,"y":0,
                       "red":1,"green":0.15,"blue":0.2,"alpha":1,"opacity":None,"track":{
                           "property":"opacity","firstFrame":8,"lastFrame":40,"firstValue":0.1,
                           "lastValue":0.9,"interpolation":"linear"}}]}, {"inertTransportReplay":True}


storyboard_prompt.request_plan = inert_provider
try:
    agent_qwen.main()
except Exception:
    print(json.dumps({"error":"AF_TEST_INERT_SCOPE_WIRE_MISMATCH"}),flush=True)
    raise SystemExit(1)
