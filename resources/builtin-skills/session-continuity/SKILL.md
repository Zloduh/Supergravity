---
name: session-continuity
description: >-
  Preserve verified task state across long conversations and context
  compactions. Use for multi-step investigations, refactors, releases, or work
  that must resume accurately after the conversation context is summarized.
---

# Session Continuity

The model's conversation context is temporary. Keep the minimum durable state
needed to resume the task without losing decisions, evidence, or next actions.

## Maintain one state file

For repository work, use a `task.md` file in the active workspace. For work
without a suitable repository, use a user-visible artifact location. Rewrite
the file as the current state; do not append a chronological transcript.

Keep exactly these sections:

### MEASURED

Facts observed directly. Include the exact command or tool call beside each
number, the result, and when it was measured. A number without a reproducible
measurement is not a fact.

### DECIDED

Decisions, their rationale, and any user approval that constrains the work.
Keep confirmed decisions separate from proposals.

### OPEN

Unresolved questions, blockers, risks, and claims that still need verification.
Name the evidence needed to close each item.

### NEXT

Ordered, concrete actions with an observable completion condition for each.
Keep the list short and remove completed actions when rewriting the state file.

Do not store credentials, tokens, private keys, or unrelated conversation
content. Link to relevant files and reports rather than copying their contents.

## Evidence discipline

- Report what the measurement actually observes. A file size does not prove what
  the UI rendered; a passing build does not prove runtime behavior.
- Do not resolve a question using a proxy measurement unless the proxy and the
  claim are the same observation.
- Mark estimates as estimates and unknowns as unknown. Do not turn a plausible
  explanation into a confirmed cause.
- Register durable success conditions with `manage_acceptance_criteria` so they
  remain visible across compaction.

## After compaction

1. Read the state file before continuing.
2. Check `OPEN` and acceptance criteria; do not assume earlier conclusions were
   verified.
3. Re-run any measurement whose result is about to guide a decision.
4. Continue from `NEXT`, then rewrite the state file when evidence or decisions
   change.
