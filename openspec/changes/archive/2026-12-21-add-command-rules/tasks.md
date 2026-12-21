# Implementation tasks

## 1. Manifest and profile data

- [x] Add a shared rule and decision model with strict validation and normalized token comparison.
- [x] Parse and serialize optional `project.commandRules` in V2, preserving existing manifests and rejecting path-scoped rules.
- [x] Parse profile rules and retain their Marketplace and profile identity.
- [x] Test round trips, trailing `*` equivalence, agent filters, invalid syntax, unknown fields, and legacy files.

## 2. Activation and approvals

- [x] Resolve forced and root-selected rules per configured agent, deduplicating by token prefix and applying the most restrictive decision.
- [x] Report path-selected rules applied at root as INFO. Skip and report unapproved root-selected optional-profile allows. Apply optional asks and denies without approval.
- [x] Extend `selections.yaml` with per-rule approval snapshots, preserving hook choices and existing selection files.
- [x] Add config UI actions to approve and revoke optional root-profile allows. Invalidate approvals when rule contents change.
- [x] Test source ordering, conflicting decisions, agent filters, profile changes, revocation, and root activation of path selections.

## 3. Native rendering and reconciliation

- [x] Add Claude permission rendering for the host tool and union it with merged native settings.
- [x] Track only entries added by AgentEnv under `.agents/`, remove stale owned entries before native overlays, and preserve pre-existing permissions.
- [x] Generate the managed Codex rules file with a header, escaped literals and justification. Preserve `default.rules` and reject an unowned destination.
- [x] Handle empty rule sets, repeated apply, removed agents, malformed state, and write failures without overwriting user files.
- [x] Update managed-home validation and doctor checks to recognize generated permissions and detect rule-output drift.
- [x] Include rule changes and skipped rules in dry-run and diagnostics without modifying files.
- [x] Test both native formats, ownership collisions, deletion, idempotency, disabled agents, and failure recovery using isolated homes.

## 4. Verification

- [x] Check literal Codex rule fixtures locally with `codex execpolicy check` and review the native permission documentation.
- [x] Verify Codex discovers the generated rules through the managed `CODEX_HOME` on macOS and check all three native decisions.
- [ ] Confirm native Codex sandbox behavior on supported hosts. On macOS, the native read-only and workspace profiles passed outside the session sandbox. Other hosts remain unverified.
- [ ] Verify native Claude PowerShell permission behavior on Windows.
- [x] Test Bash and PowerShell output and configure Windows validation for pushes to `develop`.
- [x] Run formatting, Clippy, and the complete Rust test suite, including end-to-end apply and dry-run fixtures.
- [x] Validate the dummy Marketplace and project examples against the implemented parser and inspect generated homes in an isolated copy.

On 2026-12-21 the native Codex test passed with Codex 0.179.0 on macOS, and the repository formatting, Clippy and test checks passed. Native Windows verification remains open as noted above.

The opt-in native Codex test can be run with `cargo test --locked --lib native_codex_checks_and_discovers_managed_rules -- --ignored`. It passed locally with Codex 0.177.4. A separate macOS sandbox probe confirmed that the read-only profile denied a temporary file write and the workspace profile permitted it. The probe required execution outside the session sandbox. The dummy rendering check disabled native plugin installation in the isolated copy. Windows CI exercises generated output with fake native CLIs. Native PowerShell behavior remains to be verified on Windows.
