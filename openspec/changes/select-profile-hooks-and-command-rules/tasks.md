# Tasks

## 1. Selections

- [ ] Allow root item selections for forced profiles and retain existing optional selections.
- [ ] Store and validate command-rule snapshots for all decisions and scopes. Treat absent lists as empty.
- [ ] Ensure enabling a profile never selects hooks or rules and disabling an optional profile clears its scoped selections.
- [ ] Cover existing selection files, new items, changed rules, revocation and root inheritance in tests.

## 2. Apply

- [ ] Filter forced and optional profile hooks and rules by saved selections before resolving output.
- [ ] Accept explicitly selected path rules at root and report their project-wide effect. Keep path-only AI hook scope guards and root-only Git hooks.
- [ ] Report unmatched rule snapshots without suppressing project rules or prompting during apply.
- [ ] Test forced and optional profiles, all rule decisions, agent filtering, dry-run and removal of previously managed output.

## 3. Config

- [ ] Make individual hooks and rules selectable for forced and optional profiles while keeping inherited selections locked.
- [ ] Show rule details on selection and persist or revoke the matching snapshot.
- [ ] Add the red path notice below the heading using the shared TUI styling. Test global, path and narrow-terminal views.
- [ ] Test save and reload, including selecting and revoking items without changing unrelated selections.

## 4. Documentation and verification

- [ ] Document the migration for previously automatic forced items and unselected restrictions.
- [ ] Align the Framework Marketplace and project configuration contracts with explicit selection and path-rule activation.
- [ ] Update framework and example documentation to explain selection, root registration and path scope.
- [ ] Run OpenSpec validation and the repository's Rust formatting, Clippy and test checks when implementing.
