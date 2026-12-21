#!/usr/bin/env bash
set -euo pipefail

: "${GH_REPO:?GH_REPO is required}"
: "${GITHUB_OUTPUT:?GITHUB_OUTPUT is required}"
commit=$(git rev-parse 'HEAD^{commit}')

for attempt in $(seq 1 60); do
  runs=$(gh api --method GET "repos/$GH_REPO/actions/runs" \
    -f head_sha="$commit" -f event=push -F per_page=100)
  run=$(jq -c --arg sha "$commit" '
    [.workflow_runs[] | select(
      (.path | split("@")[0]) == ".github/workflows/build.yml" and
      .head_branch == "main" and .head_sha == $sha and .event == "push"
    )] | sort_by(.created_at, .id) | last // empty
  ' <<< "$runs")
  if [[ -n "$run" ]]; then
    run_id=$(jq -r '.id' <<< "$run")
    status=$(jq -r '.status' <<< "$run")
    if [[ "$status" == "completed" ]]; then
      conclusion=$(jq -r '.conclusion' <<< "$run")
    else
      if ! gh run watch "$run_id" --repo "$GH_REPO" --exit-status --interval 20; then
        echo "Build $run_id for $commit did not succeed." >&2
        exit 1
      fi
      conclusion=$(gh run view "$run_id" --repo "$GH_REPO" --json conclusion --jq .conclusion)
    fi
    if [[ "$conclusion" != "success" ]]; then
      echo "Build $run_id for $commit ended with $conclusion." >&2
      exit 1
    fi
    echo "run_id=$run_id" >> "$GITHUB_OUTPUT"
    exit 0
  fi
  echo "Waiting for a main build for $commit ($attempt/60)."
  sleep 10
done

echo "No matching main build found for $commit." >&2
exit 1
