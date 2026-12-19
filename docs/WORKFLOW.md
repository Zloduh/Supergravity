# Work pipeline

The standard path for any change in this repo, whether it is implemented by a
human, the Supergravity agent, agy, or claude. Follow the stages in order;
do not skip the audit gate.

```
BACKLOG.md  ->  implement  ->  /ponytail-audit  ->  fix all findings
            ->  COMPLETED_BACKLOG.md  ->  release prep  ->  RC  ->  tag
```

## 1. Log it

Agreed work starts as an entry in [BACKLOG.md](BACKLOG.md) using its exact
entry format (What / Why / Decision / Done when / Target, plus Environment
when behavior is machine-dependent). No entry, no work.

## 2. Pull and implement

An agent pulls **one backlog item at a time**. Implement with focused changes
and tests for anything the change fixes or introduces. Existing behavior is
preserved unless the backlog item says otherwise.

## 3. Audit gate

After the implementation is complete and its tests pass, run
`/ponytail-audit`.

- **All findings are fixed** before the item may move on. "Findings deferred"
  is not an allowed state for a pulled item; if a finding is genuinely
  out of scope, that decision belongs to the user, made explicitly.
- The full audit report is saved outside the repo, in the session brain
  directory (`~/.supergravity/brain/<session>/audit-<topic>.md`). Audit
  reports are never committed; `CHANGELOG.md` is for user-facing release
  notes only.
- **Security findings** are fixed with the same rigor but must be named
  explicitly in the completion note, with the fix and its verification, so
  the user can review them in the diff before commit.

## 4. Complete

When implementation, tests, and all audit-finding fixes are verified, move
the item from `BACKLOG.md` to
[COMPLETED_BACKLOG.md](COMPLETED_BACKLOG.md) with an engineering note and
test evidence. This is the verified-but-unreleased queue.

## 5–7. Release train

Release preparation, release-candidate testing, and tagging follow
[RELEASING.md](RELEASING.md) exactly: select completed items, write the
dated `CHANGELOG.md` entry from them, bump all version locations, run the
release checks, then tag. The `COMPLETED_BACKLOG.md` queue is only drained
after a release is successfully published.