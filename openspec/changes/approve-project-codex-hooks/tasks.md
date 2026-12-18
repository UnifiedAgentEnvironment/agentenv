# Implementation tasks

## 1. Private approvals

- [ ] 1.1 Extend the private selection model with optional, stable AI hook approval snapshots. Preserve existing selections and unrelated rule approvals on round trip.
- [ ] 1.2 Resolve approvals by Marketplace, profile, scope and hook ID. Compare event, matcher, commands and agent filter; report missing or stale approvals.
- [ ] 1.3 Add project configuration review, approval and revocation for Codex hooks, including explicitly reviewed forced hooks. Show changed definitions and preserve other selections.
- [ ] 1.4 Test activation, revocation, legacy selections, changed definitions and scope isolation.

## 2. Native Codex state

- [ ] 2.1 Implement Codex-compatible hook identity and hash calculation for the final rendered hook groups. Cover matcher normalization, event labels, indices and platform-specific source paths.
- [ ] 2.2 Generate `hooks.state` entries in the target root's `.codex/config.toml` for explicitly approved Codex hooks only. Merge TOML and preserve unrelated settings.
- [ ] 2.3 Track owned entries in local workspace state. Reconcile removals and changed keys, preserve pre-existing entries, and report conflicts or external edits before writing.
- [ ] 2.4 Integrate the plan with apply, dry-run, doctor and safe write recovery. Test repeated apply, deselection, malformed TOML, conflicts and disabled Codex.
- [ ] 2.5 Compare generated keys and hashes with native Codex discovery using isolated fixtures. Cover multiple hooks per event, matchers, scoped hooks, ordering changes and Windows paths.

## 3. Managed start and documentation

- [ ] 3.1 Verify private approvals against generated hooks before passing scoped session overrides to Codex versions that ignore project state. Preserve native project trust checks and existing launch arguments.
- [ ] 3.2 Test that changed hooks, forged target entries and unrelated hooks never receive session trust. Verify Claude Code and Git hooks remain unchanged.
- [ ] 3.3 Add opt-in native Codex integration coverage for hook discovery and trust status using an isolated home. Document supported versions, legacy review and direct-launch limitations.
- [ ] 3.4 Run formatting, Clippy, the complete test suite and Windows-target checks.
