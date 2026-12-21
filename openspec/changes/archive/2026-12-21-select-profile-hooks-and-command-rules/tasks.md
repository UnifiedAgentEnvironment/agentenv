# Tasks

## 1. Manifest and trust

- [x] Default `agentenv` and the new `trusted` Marketplace flag to false when reading manifests and creating Config entries.
- [x] Parse, validate and serialize `trusted` independently of native plugin registration and AgentEnv opt-in.
- [x] Clear trust and source-bound selections when Config changes a Marketplace source, ref or sparse selection.
- [x] Treat forced profiles from untrusted sources as explicitly selectable profiles. Keep trusted forced profiles active at root.
- [x] Test absent flags, explicit opt-in, trust changes and source changes.

## 2. Selections

- [x] Default eligible hooks and command rules to selected in Config only for trusted sources and active profiles.
- [x] Persist explicit choices, including deselections, and distinguish them from trust-generated selections.
- [x] Store and validate command-rule snapshots for all decisions and scopes. Treat absent lists as empty.
- [x] Ensure removing trust invalidates automatic selections while preserving explicit choices for the same source.
- [x] Cover existing selection files, new items, changed rules, revocation and root inheritance in tests.

## 3. Apply

- [x] Filter profile activation, hooks and rules by saved selections and current trust before resolving output.
- [x] Accept explicitly selected path rules at root and report their project-wide effect. Keep path-only AI hook scope guards and root-only Git hooks.
- [x] Report unmatched or invalidated selections without suppressing project rules or prompting during apply.
- [x] Test trusted and untrusted forced and optional profiles, agent filtering, dry-run and removal of previously managed output.

## 4. Config

- [x] Expose the AgentEnv and trusted toggles with safe defaults for new Marketplace entries.
- [x] Make individual hooks and rules selectable for enabled profiles, including untrusted forced profiles selected by the project lead.
- [x] Show the selection origin and rule details. Preserve explicit deselections on save, reload and metadata refresh.
- [x] Identify native profile settings for review and explain their separate behavior.
- [x] Add the red path notice below the heading using shared TUI styling. Test global, path and narrow-terminal views.

## 5. Documentation and verification

- [x] Document migration for previously automatic forced profiles and unselected restrictions.
- [x] Align the Framework Marketplace and project configuration contracts with trust, opt-in and path-rule activation.
- [x] Update framework and example documentation to explain trust, selection, root registration and path scope.
- [x] Validate OpenSpec requirements, scenarios and delta alignment structurally.
- [x] Run the repository's Rust formatting, Clippy and test checks.
- [ ] Run the OpenSpec CLI strict validation when available. The package registry could not be resolved during verification.

Verification on macOS also passed the native Codex rule and hook checks and the isolated Claude Code SessionStart check. The local example preview passed with simulated native executables.
