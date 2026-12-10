#!/usr/bin/env python3
"""Reference line-oriented analysis-job worker for the AetherFlow plugin API."""
import json
import sys


def emit(job_id, event_type, **fields):
    print(json.dumps({
        "protocol": "aetherflow.analysis-job.v1",
        "jobId": job_id,
        "type": event_type,
        **fields,
    }, separators=(",", ":")), flush=True)


start = json.loads(sys.stdin.readline())
if start.get("protocol") != "aetherflow.analysis-job.v1" or start.get("type") != "start":
    raise SystemExit("invalid start request")
job_id = start["jobId"]
emit(job_id, "progress", fraction=0.25, message="Source accepted")
if not start.get("parameters", {}).get("waitForCancel", False):
    emit(job_id, "progress", fraction=1.0, message="Analysis complete")
    emit(job_id, "result", value={
        "sourceFingerprint": start["sourceFingerprint"],
        "context": start.get("context", {}),
    })
    raise SystemExit(0)

for line in sys.stdin:
    message = json.loads(line)
    if message.get("jobId") != job_id:
        continue
    if message.get("type") == "cancel":
        emit(job_id, "cancelled")
        raise SystemExit(0)
