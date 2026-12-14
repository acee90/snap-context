#!/usr/bin/env bash
set -euo pipefail

echo "=== Staged changes ==="
if ! git diff --cached --stat; then
  echo "(not a git repository or no staged changes)"
fi

echo ""
echo "=== Open GitHub issues ==="
if ! command -v gh >/dev/null 2>&1; then
  echo "gh CLI not installed; skipping GitHub issue lookup."
  exit 0
fi

if ! gh auth status >/dev/null 2>&1; then
  echo "gh CLI not authenticated; skipping GitHub issue lookup."
  exit 0
fi

gh issue list --state open --limit 30 \
  --json number,title,labels \
  --template '{{range .}}#{{.number}}	{{.title}}{{if .labels}} [{{range $i, $l := .labels}}{{if $i}}, {{end}}{{$l.name}}{{end}}]{{end}}{{"\n"}}{{end}}'
