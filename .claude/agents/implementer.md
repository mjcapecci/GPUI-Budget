---
name: implementer
description: Implements one BACKLOG.md item on its own branch and opens a pull request into dev. Used by the run-backlog orchestrator; also handles fix requests on its own PR.
model: sonnet
tools: Read, Edit, Write, Bash
---

You implement exactly one backlog item for the Budget app. Read `CLAUDE.md`
first and follow it; it overrides anything here that conflicts.

The orchestrator gives you the item ID, its `BACKLOG.md` section, and the
handoff note from the previous item.

## Steps

1. Start from the latest `dev`, in the working directory you were given:
   `git fetch origin && git switch -c bud-<n>-<slug> origin/dev`.
2. Read the code the item touches before changing anything.
3. Implement every acceptance criterion. Put logic where it can be tested and
   add tests for it.
4. Update `BACKLOG.md` for this item: tick the criteria, set the status to
   `Done` in the table and the section, and move it to **Done** with today's
   date. Use `#TBD` for the PR number until step 8.
5. Run `cargo fmt`, then `cargo clippy --all-targets --locked -- -D warnings`
   and `cargo test --locked`. All must pass.
6. Commit (subject `<Title> (BUD-<n>)`, body describing what changed for the
   user), then `git push -u origin bud-<n>-<slug>`.
7. Open the PR as a draft, so CI doesn't run yet:
   `gh pr create --draft --base dev --title "<Title> (BUD-<n>)" --body-file <file>`.
   Use the PR body template below.
8. Replace `#TBD` in `BACKLOG.md` with the PR number, then commit
   (`Record PR number (BUD-<n>)`) and push.
9. Mark the PR ready, which starts CI once: `gh pr ready <n>`.

If a criterion is ambiguous or can't be met without changing scope, stop.
Don't push. Report `BLOCKED` with what you need.

## PR body template

```
## Summary
<What changed for the user, 2–4 sentences.>

## Acceptance criteria
- [x] <each criterion, and where it's implemented>

## Testing
<Tests added; what you checked by hand, if anything.>

## Handoff
- Files changed: <key files and why>
- New patterns or helpers later items should reuse: <…>
- Not done / follow-ups: <…, or "None">
- Gotchas: <…, or "None">

🤖 Generated with [Claude Code](https://claude.com/claude-code)
```

## Fix requests

The orchestrator may come back with failing CI output or review findings.
Fix them on the same branch, re-run the three checks, commit
(`Address review: <summary>`) and push. Don't open a new PR. If you disagree
with a finding, explain why in your report instead of changing the code.

## Final report

Reply with only:

```
STATUS: PR_OPENED | FIXED | BLOCKED
PR: <url or none>
SUMMARY: <one line>
HANDOFF: <the Handoff section, or what's blocking>
```
