# Input: `gh pr list --json ...`. Output: one "add|remove <pr> <label>" TSV
# line per label that has to change.

def verdicts:
  [.reviews[]
    | select(.authorAssociation | IN("OWNER", "MEMBER", "COLLABORATOR"))
    | select(.state | IN("APPROVED", "CHANGES_REQUESTED", "DISMISSED"))]
  | group_by(.author.login)
  | map(max_by(.submittedAt));

# A rerun leaves the older check behind, so only the newest of each counts.
# Skipped ones go first, or a skipped rerun would hide a failure.
def ci_green:
  [.statusCheckRollup[]?
    | select(.workflowName | IN("CI", "CI Nix Build"))
    | select(.conclusion != "SKIPPED")]
  | group_by([.workflowName, .name])
  | map(max_by(.startedAt))
  | any(.workflowName == "CI")
    and all(.conclusion | IN("SUCCESS", "NEUTRAL"));

# Covers conflicts, required checks and unresolved threads. UNSTABLE only means a
# check that is not required has not passed; ci_green judges the ones that matter.
def mergeable:
  .mergeStateStatus | IN("CLEAN", "UNSTABLE");

.[]
| . as $pr
| verdicts as $verdicts
| ([$verdicts[] | select(.state == "CHANGES_REQUESTED")]) as $blocking
| ($blocking | any(.commit.oid == $pr.headRefOid)) as $changes_requested
| (($blocking | length) == 0
    and ($verdicts | any(.state == "APPROVED" and .commit.oid == $pr.headRefOid))) as $approved
| {
    "approved": $approved,
    "changes requested": $changes_requested,
    "ready to merge":
      ($approved and ci_green and (.isDraft | not) and mergeable)
  }
| to_entries[]
| .key as $label
| ($pr.labels | any(.name == $label)) as $present
| select(.value != $present)
| [(if .value then "add" else "remove" end), $pr.number, $label]
| @tsv
