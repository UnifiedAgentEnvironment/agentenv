# Implementation tasks

## 1. Manifest and profile data

- [x] Add a shared rule and decision model with strict validation and normalized token comparison.
- [x] Parse and serialize optional `project.commandRules` in V2, preserving existing manifests and rejecting path-scoped rules.
- [x] Parse profile rules and retain their Marketplace and profile identity.
- [x] Test round trips, trailing `*` equivalence, agent filters, invalid syntax, unknown fields, and legacy files.

## 2. Activation and approvals

- [x] Resolve forced and root-selected rules per configured agent, deduplicating by token prefix and applying the most restrictive decision.
- [x] Skip and report path-only rules and unapproved optional-profile allows. Apply optional asks and denies without approval.
- [x] Extend `selections.yaml` with per-rule approval snapshots, preserving hook choices and existing selection files.
- [x] Add config UI actions to approve and revoke optional root-profile allows. Invalidate approvals when rule contents change.
- [x] Test source ordering, conflicting decisions, agent filters, profile changes, revocation, and path-only selections.

## 3. Native rendering and reconciliation

- [x] Add Claude permission rendering for the host tool and union it with merged native settings.
- [x] Track only entries added by AgentEnv under `.agents/`, remove stale owned entries before native overlays, and preserve pre-existing permissions.
- [x] Generate the managed Codex rules file with a header, escaped literals and justification. Preserve `default.rules` and reject an unowned destination.
- [x] Handle empty rule sets, repeated apply, removed agents, malformed state, and write failures without overwriting user files.
- [ ] Update managed-home validation and doctor checks to recognize generated permissions and detect rule-output drift.
- [ ] Include rule changes and skipped rules in dry-run and diagnostics without modifying files.
- [ ] Test both native formats, ownership collisions, deletion, idempotency, disabled agents, and failure recovery using isolated homes.

## 4. Verification

- [x] Check literal Codex rule fixtures locally with `codex execpolicy check` and review the native permission documentation.
- [ ] Verify Codex discovers the generated rules through the managed `CODEX_HOME` and confirm sandbox limitations on supported hosts.
- [ ] Verify Claude PowerShell behavior on Windows and test host-specific output on supported platforms.
- [ ] Run formatting, Clippy, and the complete Rust test suite, including end-to-end apply and dry-run fixtures.
- [ ] Validate the dummy Marketplace and project examples against the implemented parser and inspect generated homes.
