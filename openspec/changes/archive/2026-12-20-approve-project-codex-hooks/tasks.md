# Implementation tasks

## 1. Resolve project selections

- [x] 1.1 Resolve enabled hooks from existing selections and forced profiles, respecting agent filters and scope.
- [x] 1.2 Show effective selections in config without a second per-agent approval.
- [x] 1.3 Test legacy selections, forced profiles, changed definitions and scope isolation.

## 2. Native Codex state

- [x] 2.1 Implement Codex-compatible hook identity and hash calculation for the final rendered groups. Cover matcher normalization, event labels, indices and platform-specific source paths.
- [x] 2.2 Generate `hooks.state` entries in the target root's `.codex/config.toml` for enabled Codex hooks. Merge TOML and preserve unrelated settings.
- [x] 2.3 Track owned entries in local workspace state. Reconcile removals and changed keys, preserve pre-existing entries, and report conflicts or external edits before writing.
- [x] 2.4 Integrate the plan with apply, dry-run, doctor and safe write recovery. Test repeated apply, deselection, malformed TOML, conflicts and disabled Codex.
- [x] 2.5 Compare generated keys and hashes with native Codex discovery using isolated fixtures. Cover multiple hooks per event, matchers, scoped hooks, ordering changes and Windows paths.

## 3. Managed start and documentation

- [x] 3.1 Verify project selections against generated hooks before passing scoped session overrides to Codex versions that ignore project state. Preserve native project trust checks and existing launch arguments.
- [x] 3.2 Test that forged target entries and unrelated hooks never receive session trust. Verify Claude Code and Git hooks remain unchanged.
- [x] 3.3 Add opt-in native Codex integration coverage. Document supported versions, source updates and direct-launch limitations.
- [x] 3.4 Run formatting, Clippy, the complete test suite and Windows-target checks.
