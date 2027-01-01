#!/usr/bin/env python3
"""Inspect or explicitly select a mode for the isolated Gemma scope-rule trial."""
import argparse
import json
import os
from pathlib import Path
import stat
import subprocess
import tempfile

RULE = "gemma26qat/creative-work-order-v1/projectEdit/no-story-fields"
COUNTS = ("first_pass", "first_rejection", "repaired", "other_failure")
FILE = "Assistant Retry Ledger v1.json"


def load(path):
    try:
        info = path.lstat()
    except FileNotFoundError:
        return dict(version=1, rule=RULE, mode="observe",
                    control=dict.fromkeys(COUNTS, 0), guided=dict.fromkeys(COUNTS, 0))
    if not stat.S_ISREG(info.st_mode) or info.st_size > 4096:
        raise ValueError("Ledger must be a small regular file")
    v = json.loads(path.read_text())
    if (set(v) != {"version", "rule", "mode", "control", "guided"}
            or v["version"] != 1 or v["rule"] != RULE
            or v["mode"] not in ("observe", "trial", "promoted")):
        raise ValueError("Unsupported ledger version, rule or mode")
    for c in (v["control"], v["guided"]):
        if set(c) != set(COUNTS) or not all(type(n) is int and 0 <= n <= 2**32-1 for n in c.values()):
            raise ValueError("Invalid ledger count")
    return v


def may_promote(v):
    c, g = v["control"], v["guided"]
    return (c["first_rejection"] >= 2 and c["repaired"] >= 2
            and g["first_pass"] >= 3 and g["first_rejection"] == 0 and g["other_failure"] == 0)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("profile", type=Path, help="Marked isolated AetherFlow Profile folder")
    p.add_argument("action", choices=("show", "trial", "promote", "rollback"))
    p.add_argument("--reviewed-independent-briefs", action="store_true",
                   help="Confirm that distinct brief comparisons were reviewed")
    a = p.parse_args()
    profile = a.profile.absolute()
    if profile != profile.resolve(strict=True) or profile.name != "Profile":
        p.error("Use the exact isolated Profile directory")
    marker = profile / ".aetherflow-local-test-profile"
    if not stat.S_ISREG(marker.lstat().st_mode) or marker.read_bytes() != b"AetherFlow local test profile v1\n":
        p.error("Not a marked isolated profile")
    directory = profile / "AetherFlow"
    if directory.resolve(strict=True) != directory:
        p.error("Application data directory is redirected")
    path = directory / FILE
    if a.action != "show":
        processes = subprocess.check_output(["/bin/ps", "-axo", "comm="], text=True).splitlines()
        app = str(profile.parent / "AetherFlow Gemma QAT Test.app/Contents/MacOS/aetherflow-studio")
        if any(s.strip() == app for s in processes):
            p.error("Quit the isolated test app before changing its trial mode")
    v = load(path)
    if a.action == "promote" and not (may_promote(v) and a.reviewed_independent_briefs):
        p.error("Promotion blocked: reviewed independent comparisons and passing evidence required")
    if a.action != "show":
        v["mode"] = {"trial": "trial", "promote": "promoted", "rollback": "observe"}[a.action]
        with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as f:
            tmp = Path(f.name)
            try:
                json.dump(v, f, indent=2)
                f.flush()
                os.fsync(f.fileno())
                os.replace(tmp, path)
            finally:
                tmp.unlink(missing_ok=True)
    print(json.dumps(v, indent=2))


if __name__ == "__main__":
    main()
