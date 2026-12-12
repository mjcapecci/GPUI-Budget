#!/bin/bash
# PreToolUse guard for autonomous runs. Blocks commands and edits that could
# bypass review, rewrite history, lose work or loosen these guardrails.
# Exit 2 blocks the tool call and shows the message to Claude.

input=$(cat)
tool=$(jq -r '.tool_name // ""' <<<"$input")
cwd=$(jq -r '.cwd // ""' <<<"$input")

block() {
  echo "Blocked by .claude/hooks/guard.sh: $1" >&2
  exit 2
}

# Paths only a person may change, relative to the repository root.
protected='(^|/)(\.github|\.claude)/|(^|/)CLAUDE\.md$'

# Agent worktrees live in .claude/worktrees/ of the main checkout, so their
# absolute paths contain .claude/ even for files like src/db.rs.

# Prints a file path relative to the root of the repository or worktree that
# contains it. Prints the path unchanged if there's no repository, or if the
# relative path would step outside the root with "..".
repo_relative() {
  local path=$1 dir=$1 rest="" root full rel
  while [[ -n "$dir" && ! -d "$dir" ]]; do
    rest="/$(basename "$dir")$rest"
    dir=$(dirname "$dir")
  done
  dir=$(cd "$dir" 2>/dev/null && pwd -P) || { echo "$path"; return; }
  root=$(git -C "$dir" rev-parse --show-toplevel 2>/dev/null) || { echo "$path"; return; }
  root=$(cd "$root" && pwd -P)
  full="$dir$rest"
  rel=${full#"$root"/}
  if [[ "$rel" == "$full" || "/$rel/" == *"/../"* ]]; then
    echo "$path"
  else
    echo "$rel"
  fi
}

case "$tool" in
  Edit|Write|NotebookEdit|MultiEdit)
    path=$(jq -r '.tool_input.file_path // .tool_input.notebook_path // ""' <<<"$input")
    if [[ "$(repo_relative "$path")" =~ $protected ]]; then
      block "$path is maintained by a person. Describe the change you need in the PR instead."
    fi
    exit 0
    ;;
  Bash) ;;
  *) exit 0 ;;
esac

cmd=$(jq -r '.tool_input.command // ""' <<<"$input")

# Paths into a worktree are checked relative to the worktree, so strip the
# ".../.claude/worktrees/<name>/" prefix. Leaving a worktree with ".." could
# reach the main checkout's .claude/, so that's refused outright.
if [[ "$cmd" =~ \.claude/worktrees/[^[:space:]]*\.\. ]]; then
  block "paths that use .. inside .claude/worktrees/ aren't allowed. Use a path inside the worktree."
fi
worktree_prefix=$'[^[:space:]"\'=]*\\.claude/worktrees/[^./[:space:]][^/[:space:]]*/?'
writes=$(sed -E "s#$worktree_prefix##g" <<<"$cmd")

# Writing to protected paths from the shell.
if [[ "$writes" =~ \>[[:space:]]*[^[:space:]]*(\.github|\.claude)/ ]] ||
   [[ "$writes" =~ \>[[:space:]]*[^[:space:]]*CLAUDE\.md ]] ||
   [[ "$writes" =~ (sed|perl)[[:space:]]+(-[a-zA-Z]*[[:space:]]+)*-i.*(\.github/|\.claude/|CLAUDE\.md) ]] ||
   [[ "$writes" =~ (^|[[:space:];&|])(tee|mv|cp|rm|touch|ln|chmod)[[:space:]].*(\.github/|\.claude/|CLAUDE\.md) ]]; then
  block "the command writes to .github/, .claude/ or CLAUDE.md, which only a person may change."
fi

# Skipping checks or hooks.
if [[ "$cmd" =~ --no-verify ]]; then
  block "--no-verify skips checks."
fi

# Pushing.
if [[ "$cmd" =~ git[[:space:]]+([^|;&]*[[:space:]])?push ]]; then
  if [[ "$cmd" =~ push.*([[:space:]](-f|--force|--force-with-lease|--force-if-includes)([[:space:]=]|$)|[[:space:]]\+[^[:space:]]) ]]; then
    block "force-pushing rewrites history."
  fi
  if [[ "$cmd" =~ push.*([[:space:]:/]|refs/heads/)(main|dev)([[:space:]]|$) ]]; then
    block "dev and main only change through merged pull requests. Push a bud-<n>-<slug> branch."
  fi
  if [[ "$cmd" =~ push.*[[:space:]](--delete|-d|--mirror|--all|--tags)([[:space:]]|$) ]]; then
    block "deleting, mirroring or bulk-pushing refs isn't allowed."
  fi
  branch=$(git -C "${cwd:-.}" rev-parse --abbrev-ref HEAD 2>/dev/null)
  if [[ "$branch" == "main" || "$branch" == "dev" ]] && ! [[ "$cmd" =~ bud- ]]; then
    block "you're on $branch. Create a bud-<n>-<slug> branch and push that."
  fi
fi

# Destroying local work or branches.
if [[ "$cmd" =~ git[[:space:]]+reset[[:space:]].*--hard ]] ||
   [[ "$cmd" =~ git[[:space:]]+clean[[:space:]]+-[a-zA-Z]*f ]] ||
   [[ "$cmd" =~ git[[:space:]]+(checkout|restore)[[:space:]].*[[:space:]]\.([[:space:]]|$) ]] ||
   [[ "$cmd" =~ git[[:space:]]+stash[[:space:]]+(drop|clear) ]] ||
   [[ "$cmd" =~ git[[:space:]]+branch[[:space:]].*-D[[:space:]]+(main|dev)([[:space:]]|$) ]] ||
   [[ "$cmd" =~ git[[:space:]]+(filter-branch|filter-repo|update-ref) ]]; then
  block "the command can discard work or rewrite history."
fi

# Recursive force-delete, except build output.
if [[ "$cmd" =~ (^|[[:space:];&|])rm[[:space:]]+(-[a-zA-Z]*r[a-zA-Z]*f|-[a-zA-Z]*f[a-zA-Z]*r|-r[[:space:]]+-f|-f[[:space:]]+-r) ]] &&
   ! [[ "$cmd" =~ rm[[:space:]]+-[a-zA-Z]+[[:space:]]+(\./)?target(/[^[:space:]]*)?[[:space:]]*$ ]]; then
  block "rm -rf isn't allowed (except on target/)."
fi

# GitHub: no admin merges, settings changes, releases or deletions.
if [[ "$cmd" =~ gh[[:space:]]+pr[[:space:]]+merge.*--admin ]]; then
  block "--admin bypasses the branch rules."
fi
if [[ "$cmd" =~ gh[[:space:]]+(repo[[:space:]]+(edit|delete|rename|archive)|release|secret|variable|ruleset|workflow[[:space:]]+(disable|enable)) ]]; then
  block "repository settings, releases, secrets and workflows are managed by a person."
fi
if [[ "$cmd" =~ gh[[:space:]]+api ]] &&
   [[ "$cmd" =~ (-X|--method)[[:space:]]*(POST|PUT|PATCH|DELETE)|[[:space:]](-f|-F|--field|--raw-field|--input)[[:space:]] ]]; then
  block "gh api is read-only here. Use gh pr commands for pull requests."
fi

exit 0
