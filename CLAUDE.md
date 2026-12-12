# Budget

A macOS personal budgeting app in Rust, built on GPUI (`gpui-kit`) with a
SQLite database (`rusqlite`, bundled).

## Layout

- `src/main.rs` — opens the database (`BUDGET_DB` overrides the path) and the window.
- `src/db.rs` — all SQL. Schema changes are appended to `MIGRATIONS`; never
  edit an existing migration. Tests use `Db::open_in_memory()`.
- `src/model.rs` — plain data types (`Money`, `Month`, `Transaction`, …).
- `src/state.rs` — `AppState`: every mutation writes to SQLite, then reloads
  the cached data for the selected month.
- `src/import.rs` — CSV and screenshot import.
- `src/ui/` — one file per page; shared helpers in `src/ui/mod.rs`.
- `BACKLOG.md` — the work queue and the spec for each item.

## Commands

All three must pass before a commit (CI runs the same on every PR):

```sh
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --locked
```

`cargo fmt` fixes formatting. Pass `--locked`; if a dependency really must
change, say why in the PR.

## Conventions

- Match the surrounding code: naming, comment density, doc comments on
  public items, `anyhow::Result` with `.context(...)` for errors.
- UI text is short and plain, in sentence case.
- Logic goes in `db.rs`, `model.rs` or `state.rs` where it can be tested;
  views stay thin. Add tests for new logic next to the existing ones.
- No new dependencies unless the backlog item needs one; justify it in the PR.
- Keep changes scoped to the backlog item. Note unrelated problems in the PR
  instead of fixing them.

## Workflow

- Branches come off `dev` and merge back into `dev` by pull request. `main`
  is for releases: every push to `main` publishes a nightly build.
- Branch names: `bud-<n>-<short-slug>`. Commit subject: `<Title> (BUD-<n>)`,
  then a body describing what changed for the user.
- A backlog item is done when every acceptance criterion is checked off,
  checks pass, and `BACKLOG.md` is updated (status in the table and the
  section, criteria ticked, moved to **Done** with the date and PR number).
- If a criterion is unclear or can't be met, don't guess at scope: stop and
  report the item as blocked, saying what's needed. A person decides, and
  marks it `Blocked` in `BACKLOG.md` if it should wait.

## Guardrails

`.github/`, `.claude/` and this file are maintained by a person. Agents must
not edit them, push to `dev` or `main` directly, force-push, bypass checks
(`--no-verify`, `gh pr merge --admin`) or change repository settings. A hook
in `.claude/hooks/guard.sh` enforces this.
