---
name: run-backlog
description: Works through BACKLOG.md items one at a time with no one watching. For each item an implementer agent opens a PR into dev, CI and a separate reviewer agent check it, and it merges automatically. Pass item IDs (e.g. "BUD-4 BUD-5") or nothing for every "To do" item in table order.
disable-model-invocation: true
---

# Run the backlog

You're the orchestrator. You don't write feature code. You start agents,
pass context between them, enforce the gates below and keep a log. Keep your
own context small: read agent reports, not their transcripts, and don't read
source files unless you have to make a decision.

Arguments: `$ARGUMENTS` (item IDs, or empty for every `To do` item).

## Preflight

Stop and tell the user if any of these fail:

1. `"$CLAUDE_PROJECT_DIR"/.claude/hooks/guard.sh` exists, so the guardrails
   are active. If it's missing, the session isn't running from a checkout
   that has them.
2. `gh auth status` succeeds.
3. `git fetch origin` works, and `origin/dev` has `.github/workflows/ci.yml`
   (`git show origin/dev:.github/workflows/ci.yml`).
4. Build the queue from `git show origin/dev:BACKLOG.md`: the requested IDs,
   or every `To do` item in table order. Skip items that are `In progress`,
   `Blocked` or `Done`, and say so.

Then print the queue and start. Don't ask for confirmation.

## For each item

Keep counters: `fix_rounds` (max **2** per item; each round fixes CI and/or
review findings together).

### 1. Implement

Start an `implementer` agent with `isolation: "worktree"`. Its prompt must
contain:
- The item ID and its full `BACKLOG.md` section, copied from `origin/dev`.
- The previous item's handoff (or "First item in this run"), plus one line
  per item already merged in this run: `BUD-<n> — <title> — PR #<n>`.
- "Today is <YYYY-MM-DD>."

If it reports `BLOCKED`, log the reason, mark the item **blocked** and move on.

### 2. CI

If the PR is still a draft, `SendMessage` the implementer to finish its step 9.
Drafts report a skipped `check`, so first wait until `check` is no longer
skipped: `gh pr checks <pr> --json name,state -q '.[] | select(.name=="check") | .state'`
(poll every 15s, up to 2 minutes). Then wait with `gh pr checks <pr> --watch --fail-fast` (timeout 600000; run it
again if it times out). If a check fails, get the log with
`gh run view <run-id> --log-failed | tail -150`. If you have rounds left,
`SendMessage` the same implementer with the failure; otherwise go to
**Give up**.

### 3. Review

Start a fresh `reviewer` agent (no worktree) with the PR number, the item's
`BACKLOG.md` section and, on re-reviews, the previous findings to verify.
Never reuse a reviewer.

- `APPROVE`: go to step 4. Keep any `minor` findings for the run summary.
- `REQUEST_CHANGES`: if you have rounds left, `SendMessage` the implementer
  with the unmet criteria and the `blocker`/`major` findings, then go back to
  step 2. Otherwise go to **Give up**.
- If the implementer disagrees with a finding, give its reasoning to the next
  reviewer, which settles it.

### 4. Merge

1. Check `gh pr diff <pr> --name-only` doesn't include `.github/`,
   `.claude/` or `CLAUDE.md`. If it does, go to **Give up**.
2. `gh pr merge <pr> --squash --auto --delete-branch`.
3. Wait for `gh pr view <pr> --json state -q .state` to be `MERGED`. If the
   merge is refused because the branch is behind `dev`, `SendMessage` the
   implementer to rebase onto `origin/dev`, re-run checks and push. That
   doesn't use up a fix round.
4. Remove the item's worktree (`git worktree remove <path>`) and
   `git fetch origin`.
5. Save the implementer's `HANDOFF` for the next item.

### Give up

Leave the PR open. Comment on it (`gh pr comment`) with why it stopped and
the outstanding findings or failing check. Mark the item **needs attention**
and move on. Later items branch from `dev`, which doesn't include it.

Stop the whole run if two items in a row end in Give up or blocked, or if
something outside an item fails (auth, the network, a guard hook that keeps
blocking the same action). Don't work around a guard hook. A block means a
person has to decide.

## Finish

Report a table to the user: item, result (merged / needs attention /
blocked / skipped), PR link, fix rounds used. Under it, list the minor
review findings and follow-ups from the handoffs, and anything that needs a
person to look at the UI. If a `PushNotification` tool is available, send a
one-line summary.
