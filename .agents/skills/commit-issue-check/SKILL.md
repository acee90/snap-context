---
name: commit-issue-check
description: >-
  Use before creating any git commit to inspect open GitHub issues in the
  current repository, match staged changes to relevant issues, include issue
  references (Refs #N / Closes #N) in Conventional Commits, and check if any
  issue checklists or statuses should be updated.
---

# Commit Issue Check

Run this workflow before every `git commit` so commits stay linked to the
repository's GitHub issues and roadmap.

## Steps

1. Inspect staged changes and open GitHub issues:
   ```bash
   ./.agents/skills/commit-issue-check/scripts/check-issues.sh
   ```
   If the script cannot reach GitHub (offline or `gh` unauthenticated), note
   that in your summary and proceed with the commit without blocking.

2. Compare the staged diff (`git diff --cached --stat`) against the open issues:
   - If the commit partially addresses an issue, add `Refs #<number>` in the
     commit message body or footer.
   - If the commit fully resolves an issue, add `Closes #<number>` (only when
     the issue's acceptance criteria are met).
   - Keep the subject line in Conventional Commits format (`feat:`, `fix:`,
     `docs:`, `refactor:`, `perf:`, `chore:`) so `release-please` continues to
     generate changelogs cleanly.

3. After committing (or opening a PR), check whether any open issue's checklist
   items were completed and update/comment on the issue if appropriate.
