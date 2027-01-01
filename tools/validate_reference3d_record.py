#!/usr/bin/env python3
"""CPU-only look-ledger structural checks, not a native authority or evidence verifier."""
import argparse
import copy
import json
import pathlib
import re
import sys

STATES = {"staged", "authored", "rendered", "artist-approved", "committed", "portable", "delivered"}
DIGEST = re.compile(r"^[0-9a-f]{64}$")
IDS = re.compile(r"^[a-zA-Z0-9_.-]{1,128}$")

def validate(doc):
    errors = []
    def require(condition, message):
        if not condition:
            errors.append(message)
    def string(value):
        return isinstance(value, str) and bool(value.strip())
    def integer(value):
        return type(value) is int and value >= 0
    def digest(value):
        return isinstance(value, str) and bool(DIGEST.fullmatch(value))
    def unique_id_list(entries, label):
        require(isinstance(entries, list), label + " must be a list")
        if not isinstance(entries, list):
            return {}
        result = {}
        for entry in entries:
            if not isinstance(entry, dict):
                errors.append(label + " entry is not an object")
                continue
            ident = entry.get("id")
            if not isinstance(ident, str) or not IDS.fullmatch(ident) or ident in result:
                errors.append(label + " needs unique valid ids")
            else:
                result[ident] = entry
        return result

    if not isinstance(doc, dict):
        return ["ledger must be an object"]
    require(doc.get("format") == "aetherflow.reference3d-look-ledger" and doc.get("version") == 1, "unknown ledger version")
    status = doc.get("status")
    require(status in STATES, "invalid status")
    require(string(doc.get("task")), "current task is required")
    require(string(doc.get("nextSmallestTest")), "record next smallest test or completed outcome")
    scope = doc.get("scope", {})
    target = doc.get("target", {})
    approval = doc.get("approval", {})
    if not all(isinstance(x, dict) for x in [scope, target, approval]):
        return errors + ["scope, target, approval must be objects"]
    for key in ["references", "decisions", "assets", "nativeEvidence", "criteria", "limitations"]:
        require(isinstance(doc.get(key), list), key + " must be a list")
    evidence = unique_id_list(doc.get("nativeEvidence"), "native evidence")
    criteria = unique_id_list(doc.get("criteria"), "criteria")
    require(1 <= len(criteria) <= 16, "record 1–16 task-relevant acceptance criteria")
    for ref in doc.get("references", []) if isinstance(doc.get("references"), list) else []:
        require(isinstance(ref, dict) and all(string(ref.get(k)) for k in ["id", "provenance", "approval", "rights"]), "reference requires ID, provenance, approval and rights")
        if isinstance(ref, dict) and ref.get("sha256") is not None:
            require(digest(ref["sha256"]), "reference digest malformed")
    for a in doc.get("assets", []) if isinstance(doc.get("assets"), list) else []:
        if not isinstance(a, dict):
            errors.append("asset entry is not an object")
            continue
        require(string(a.get("assetId")) and string(a.get("role")) and string(a.get("provenance")), "asset requires actual identity, role and provenance")
        if a.get("generated"):
            require(all(string(a.get(k)) for k in ["provider", "modelRevision", "prompt", "mode"]) and integer(a.get("seed")) and digest(a.get("rawSha256")) and digest(a.get("selectedSha256")), "generated asset requires actual model/prompt/seed and raw/selected SHA receipts")
            require(a.get("role") != "height" or a.get("physicalHeightSourceVerified") is True, "generated diffuse image cannot claim physical Height without independent verification")
    for e in evidence.values():
        require(e.get("kind") in ["native-inspection", "native-render", "native-diagnostics", "native-reopen", "native-commit", "delivery"], "unknown evidence kind")
        require(string(e.get("receipt")), "evidence needs specific native receipt")
        require(integer(e.get("sessionId")) and integer(e.get("revision")), "native evidence needs session and revision")
        if e.get("kind") in ["native-render", "native-reopen"]:
            require(integer(e.get("frame")) and integer(e.get("width")) and e.get("width", 0) > 0 and integer(e.get("height")) and e.get("height", 0) > 0, "render/reopen needs exact frame and dimensions")
            require(digest(e.get("pngSha256")) and string(e.get("quality")) and string(e.get("renderSettingsRef")), "render/reopen needs actual PNG digest, quality and settings reference")
    for c in criteria.values():
        require(string(c.get("target")), "criterion needs observable target")
        state = c.get("status")
        require(state in ["pending", "pass", "fail", "blocked"], "invalid criterion status")
        links = c.get("evidenceIds", [])
        require(isinstance(links, list) and all(isinstance(i, str) and i in evidence for i in links), "criterion evidence ids must refer to recorded evidence")
        if state == "pass":
            require(bool(links), "passed criterion needs actual evidence")
    if status in STATES - {"staged"}:
        require(string(target.get("compositionId")) and integer(target.get("sessionId")) and integer(target.get("revision")), "authored-or-later state needs actual native composition/session/revision")
        require(scope.get("approvedByHost") is True and string(scope.get("approvalReceipt")), "authored-or-later state needs recorded host-authorized scope")
    def current(kind):
        return any(e.get("kind") == kind and e.get("sessionId") == target.get("sessionId") and e.get("revision") == target.get("revision") and e.get("previewId") == target.get("previewId") for e in evidence.values())
    if status in STATES - {"staged", "authored"}:
        require(current("native-render"), "rendered-or-later state needs actual matching latest native render receipt")
        require(current("native-diagnostics"), "rendered-or-later state needs matching latest native diagnostics")
    if status in {"artist-approved", "committed", "portable", "delivered"}:
        require(approval.get("state") == "approved" and string(approval.get("receipt")), "approved-or-later state needs specific artist approval receipt")
        approved = approval.get("criterionIds")
        require(isinstance(approved, list) and bool(approved) and all(isinstance(i, str) and i in criteria and criteria[i].get("status") == "pass" for i in approved), "artist approval must identify passed criteria")
        require(all(c.get("status") == "pass" for c in criteria.values()), "all required criteria must pass or keep status partial")
    if status in {"committed", "portable", "delivered"}:
        require(current("native-commit"), "committed-or-later state needs matching actual native commit receipt")
    if status in {"portable", "delivered"}:
        require(current("native-reopen"), "portable-or-later state needs matching actual reopened native evidence")
    if status == "delivered":
        require(current("delivery"), "delivery state needs actual delivery receipt")
    return errors

def self_test(example):
    assert not validate(example)
    bad = copy.deepcopy(example); bad["status"] = "rendered"
    assert any("latest native render" in e for e in validate(bad))
    bad = copy.deepcopy(example); bad["criteria"][0]["status"] = "pass"
    assert any("passed criterion" in e for e in validate(bad))
    bad = copy.deepcopy(example); bad["status"] = "delivered"
    assert any("artist approval" in e for e in validate(bad))
    bad = copy.deepcopy(example); bad["assets"] = [{"assetId": "x", "role": "height", "provenance": "generated", "generated": True, "modelRevision": "model", "provider": "local", "prompt": "rock", "mode": "text", "seed": 1, "rawSha256": "1"*64, "selectedSha256": "2"*64}]
    assert any("physical Height" in e for e in validate(bad))
    # Synthetic structural fixture only; not a native render.
    doc = copy.deepcopy(example)
    doc["status"] = "rendered"
    doc["scope"].update(approvedByHost=True, approvalReceipt="synthetic fixture")
    doc["target"].update(compositionId="fixture",sessionId=1,revision=2,previewId=5)
    doc["nativeEvidence"] = [
        {"id":"fixture-render","kind":"native-render","receipt":"synthetic fixture only","sessionId":1,"revision":2,"previewId":5,"frame":0,"width":320,"height":180,"pngSha256":"1"*64,"quality":"fixture","renderSettingsRef":"fixture"},
        {"id":"fixture-diagnostic","kind":"native-diagnostics","receipt":"synthetic fixture only","sessionId":1,"revision":2,"previewId":5}
    ]
    assert not validate(doc)
    doc["target"]["previewId"] = 6
    assert any("latest native render" in e for e in validate(doc))
    print("7 structural ledger checks passed. Synthetic fixture is not native evidence.")

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("path", type=pathlib.Path)
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.path.stat().st_size > 262144:
        raise SystemExit("ledger exceeds 256KiB")
    doc = json.loads(args.path.read_text())
    if args.self_test:
        self_test(doc)
    errors = validate(doc)
    if errors:
        print(json.dumps({"valid":False,"errors":errors}, indent=2))
        return 1
    print(json.dumps({"valid":True,"status":doc["status"],"qualification":"Structural only; actual receipts/images/grants/artist decisions must be independently verified."}))
    return 0
if __name__ == "__main__":
    sys.exit(main())
