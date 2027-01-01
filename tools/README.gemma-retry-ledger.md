# Gemma retry-rule trial (isolated Studio only)

This build tests one reviewed rule for Gemma QAT's creative work-order v1:
existing-composition edits do not request story deliverables. The approved
guidance is fixed in host code. The ledger stores the rule ID, version, mode,
and aggregate counts for unassisted and guided first responses and repairs.
It does not store prompts, project names, model drafts, or arbitrary rules.
It does not change permissions, validation, or the installed Studio app.

Use `python3 tools/review_gemma_retry_ledger.py "/absolute/isolated/Profile" show`
to inspect the ledger. Quit the isolated app before switching modes.

- Observe (the default): count direct-edit scope outcomes without guidance.
- Trial: show the reviewed rule before the first response; keep the validator
  and exact-feedback retry unchanged. Compare fresh runs across distinct direct
  edits and verify that unrelated story requests still route correctly.
- Promote: explicit, only after at least two observed first rejections and
  repairs, three guided first passes without a guided scope failure, and review
  of independent briefs. This threshold is a pilot gate, not statistical proof.
- Rollback: return to observe without deleting the evidence.

Scope acceptance does not mean a preview was rendered or an edit applied.
Counters describe classified direct-edit scope attempts, not all Studio jobs.
