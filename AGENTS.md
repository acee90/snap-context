# Repository Guidelines for AI Agents

## Pre-Commit GitHub Issue Check

Before running `git commit` in this repository, always follow the
`commit-issue-check` skill at
[`.agents/skills/commit-issue-check/SKILL.md`](.agents/skills/commit-issue-check/SKILL.md):

1. Check open GitHub issues via `./.agents/skills/commit-issue-check/scripts/check-issues.sh` (or `gh issue list --state open --limit 30`).
2. Follow Conventional Commits (`feat:`, `fix:`, `docs:`, `refactor:`, `perf:`, `chore:`) so `release-please` works properly.
3. Reference related issues in the commit footer (`Refs #<n>` or `Closes #<n>`).

## Versioning and Commit Types

Follow [`RELEASING.md`](RELEASING.md) when choosing a commit type. Before 1.0, `feat:` and `fix:` bump the **patch** version; only `feat!:`/`BREAKING CHANGE:` or a `Release-As:` footer bumps the minor version.
