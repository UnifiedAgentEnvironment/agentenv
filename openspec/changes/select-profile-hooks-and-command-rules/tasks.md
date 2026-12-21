# Tasks

## 1. Manifest and trust

- [ ] Default `agentenv` and the new `trusted` Marketplace flag to false when reading manifests and creating Config entries.
- [ ] Parse, validate and serialize `trusted` independently of native plugin registration and AgentEnv opt-in.
- [ ] Clear trust and source-bound selections when Config changes a Marketplace source, ref or sparse selection.
- [ ] Treat forced profiles from untrusted sources as explicitly selectable profiles. Keep trusted forced profiles active at root.
- [ ] Test absent flags, explicit opt-in, trust changes and source changes.

## 2. Selections

- [ ] Default eligible hooks and command rules to selected in Config only for trusted sources and active profiles.
- [ ] Persist explicit choices, including deselections, and distinguish them from trust-generated selections.
- [ ] Store and validate command-rule snapshots for all decisions and scopes. Treat absent lists as empty.
- [ ] Ensure removing trust invalidates automatic selections while preserving explicit choices for the same source.
- [ ] Cover existing selection files, new items, changed rules, revocation and root inheritance in tests.

## 3. Apply

- [ ] Filter profile activation, hooks and rules by saved selections and current trust before resolving output.
- [ ] Accept explicitly selected path rules at root and report their project-wide effect. Keep path-only AI hook scope guards and root-only Git hooks.
- [ ] Report unmatched or invalidated selections without suppressing project rules or prompting during apply.
- [ ] Test trusted and untrusted forced and optional profiles, agent filtering, dry-run and removal of previously managed output.

## 4. Config

- [ ] Expose the AgentEnv and trusted toggles with safe defaults for new Marketplace entries.
- [ ] Make individual hooks and rules selectable for enabled profiles, including untrusted forced profiles selected by the project lead.
- [ ] Show the selection origin and rule details. Preserve explicit deselections on save, reload and metadata refresh.
- [ ] Identify native profile settings for review and explain their separate behavior.
- [ ] Add the red path notice below the heading using shared TUI styling. Test global, path and narrow-terminal views.

## 5. Documentation and verification

- [ ] Document migration for previously automatic forced profiles and unselected restrictions.
- [ ] Align the Framework Marketplace and project configuration contracts with trust, opt-in and path-rule activation.
- [ ] Update framework and example documentation to explain trust, selection, root registration and path scope.
- [ ] Run OpenSpec validation and the repository's Rust formatting, Clippy and test checks when implementing.
