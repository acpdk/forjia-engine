#!/usr/bin/env sh
# Apply the repository settings this project expects (docs/FOUNDATIONS.md, "Repository").
# Run once by a repository admin, with the GitHub CLI signed in:  sh scripts/github-settings.sh
# Safe to run again: every call sets a value or replaces the ruleset of the same name.
# Lists and nested values go as JSON on stdin: older gh releases (2.4, still packaged by Ubuntu
# 22.04) do not understand `-f "names[]=..."`.
set -eu

REPO="${FORJIA_ENGINE_GITHUB_REPO:-acpdk/forjia-engine}"
RULESET="main"

say() { printf 'github-settings: %s\n' "$*" >&2; }

say "merge options, features and description"
gh api -X PATCH "repos/$REPO" --silent \
    -f description="A game engine written for AI agents, in Rust on wgpu: levels are text, rules are code, and every command answers in JSON." \
    -F allow_squash_merge=true -F allow_merge_commit=false -F allow_rebase_merge=false \
    -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=COMMIT_MESSAGES \
    -F delete_branch_on_merge=true -F allow_auto_merge=true -F allow_update_branch=true \
    -F has_wiki=false -F has_projects=false -F has_discussions=true \
    -F web_commit_signoff_required=true

say "topics"
gh api -X PUT "repos/$REPO/topics" --silent --input - <<'JSON'
{"names": ["gamedev", "game-engine", "rust", "wgpu", "ai-agents", "llm", "sdl3", "rapier"]}
JSON

say "security: Dependabot alerts and fixes, private reporting, secret scanning, CodeQL"
gh api -X PUT "repos/$REPO/vulnerability-alerts" --silent
gh api -X PUT "repos/$REPO/automated-security-fixes" --silent
# These, and the approval rule below, need a public repository (or, for scanning, GitHub
# Advanced Security on a private one).
gh api -X PUT "repos/$REPO/private-vulnerability-reporting" --silent \
    || say "skipped private vulnerability reporting: see the error above"
gh api -X PATCH "repos/$REPO" --silent --input - <<'JSON' \
    || say "skipped secret scanning: see the error above"
{"security_and_analysis": {"secret_scanning": {"status": "enabled"},
                           "secret_scanning_push_protection": {"status": "enabled"}}}
JSON
gh api -X PATCH "repos/$REPO/code-scanning/default-setup" --silent --input - <<'JSON' \
    || say "skipped CodeQL: see the error above"
{"state": "configured", "query_suite": "default"}
JSON

say "Actions: workflows from outside contributors wait for approval"
gh api -X PUT "repos/$REPO/actions/permissions/fork-pr-contributor-approval" --silent \
    -f approval_policy=all_external_contributors \
    || say "skipped approval for outside contributors: see the error above"

# GitHub only offers the merge queue to organizations. It tests each group of changes on top of
# main, Windows included, so a branch no longer has to be up to date.
if [ "$(gh api "repos/$REPO" --jq .owner.type)" = Organization ]; then
    say "ruleset for main: merge queue, linear history, ci-fast, ci-full and ci-platforms required"
    strict=false
    platforms=',
        {"context": "ci-platforms", "integration_id": 15368}'
    queue=',
    {"type": "merge_queue", "parameters": {
      "merge_method": "SQUASH", "grouping_strategy": "ALLGREEN",
      "min_entries_to_merge": 1, "min_entries_to_merge_wait_minutes": 0,
      "max_entries_to_merge": 5, "max_entries_to_build": 3,
      "check_response_timeout_minutes": 120}}'
else
    say "ruleset for main: pull requests only, linear history, ci-fast and ci-full required"
    strict=true platforms='' queue=''
fi
ruleset_json=$(cat <<JSON
{
  "name": "main",
  "target": "branch",
  "enforcement": "active",
  "bypass_actors": [],
  "conditions": {"ref_name": {"include": ["~DEFAULT_BRANCH"], "exclude": []}},
  "rules": [
    {"type": "deletion"},
    {"type": "non_fast_forward"},
    {"type": "required_linear_history"},
    {"type": "pull_request", "parameters": {
      "required_approving_review_count": 0,
      "dismiss_stale_reviews_on_push": false,
      "require_code_owner_review": false,
      "require_last_push_approval": false,
      "required_review_thread_resolution": true,
      "allowed_merge_methods": ["squash"]}},
    {"type": "required_status_checks", "parameters": {
      "strict_required_status_checks_policy": $strict,
      "required_status_checks": [
        {"context": "ci-fast", "integration_id": 15368},
        {"context": "ci-full", "integration_id": 15368}$platforms]}}$queue
  ]
}
JSON
)
existing=$(gh api "repos/$REPO/rulesets" --jq "[.[] | select(.name == \"$RULESET\") | .id][0] // empty")
if [ -n "$existing" ]; then
    printf '%s' "$ruleset_json" | gh api -X PUT "repos/$REPO/rulesets/$existing" --silent --input -
else
    printf '%s' "$ruleset_json" | gh api -X POST "repos/$REPO/rulesets" --silent --input -
fi

say "labels"
for label in "bug:d73a4a:Something does not work" "design:5319e7:Ideas and criticism of the design" \
             "debt:fbca04:Recorded in docs/debt/" \
             "dependencies:0366d6:Pull requests that update a dependency file" \
             "github_actions:000000:Pull requests that update GitHub Actions code"; do
    name=${label%%:*}; rest=${label#*:}; color=${rest%%:*}; text=${rest#*:}
    gh api -X POST "repos/$REPO/labels" --silent -f name="$name" -f color="$color" \
        -f description="$text" 2>/dev/null \
        || gh api -X PATCH "repos/$REPO/labels/$name" --silent -f color="$color" -f description="$text"
done

say "done. Check Settings > Rules and Settings > Code security on GitHub."
