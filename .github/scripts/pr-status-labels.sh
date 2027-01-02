#!/usr/bin/env bash
# Syncs the review and CI status labels on every open PR.
# DRY_RUN=1 prints the changes without making them.
set -euo pipefail

PR_LIMIT=200
PR_FIELDS=number,isDraft,mergeStateStatus,headRefOid,labels,reviews,statusCheckRollup
MERGE_STATE_ATTEMPTS=5
MERGE_STATE_WAIT_SECS=5
FILTER="$(dirname "$0")/pr-status-labels.jq"

# GitHub works out the merge state on demand: the first read can say UNKNOWN.
for ((attempt = 1; attempt <= MERGE_STATE_ATTEMPTS; attempt++)); do
  prs="$(gh pr list --state open --limit "$PR_LIMIT" --json "$PR_FIELDS")"
  jq -e 'any(.mergeStateStatus == "UNKNOWN")' <<<"$prs" >/dev/null || break
  ((attempt == MERGE_STATE_ATTEMPTS)) || sleep "$MERGE_STATE_WAIT_SECS"
done
changes="$(jq -r -f "$FILTER" <<<"$prs")"

failed=0
while IFS=$'\t' read -r action number label; do
  [[ -n "$action" ]] || continue
  echo "$action '$label' on #$number"
  [[ -z "${DRY_RUN:-}" ]] || continue

  labels_path="repos/{owner}/{repo}/issues/$number/labels"
  if [[ "$action" == add ]]; then
    gh api --silent --method POST "$labels_path" -f "labels[]=$label" || failed=1
  else
    gh api --silent --method DELETE "$labels_path/${label// /%20}" || failed=1
  fi
done <<<"$changes"
exit "$failed"
