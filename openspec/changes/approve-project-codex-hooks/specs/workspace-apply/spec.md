## ADDED Requirements

### Requirement: Generate project-local Codex hook trust state

For configured Codex hooks with matching explicit approvals, apply SHALL write native `hooks.state` entries in `<targetdir>/.codex/config.toml`, with `enabled = true` and the matching `trusted_hash`. Each entry SHALL use the key and hash that Codex computes for the final generated `.codex/hooks.json` handler. AgentEnv SHALL account for the actual source path, event, group and handler order, matcher and rendered command. It SHALL not create trust entries for unrelated, unselected or unapproved hooks.

#### Scenario: Generate a matching entry

- **WHEN** apply generates a selected and approved Codex hook
- **THEN** the target configuration contains its native key and matching `trusted_hash`
- **AND** the hash matches Codex discovery for the generated hook

#### Scenario: Remove or change a selected hook

- **WHEN** a hook is deselected, moved to a different index or changed after approval
- **THEN** apply removes its unchanged AgentEnv-owned state entry
- **AND** a changed definition receives no new trust entry until approved

### Requirement: Reconcile hook state without replacing project settings

AgentEnv SHALL track ownership per generated state entry and preserve unrelated TOML settings and pre-existing hook state. It SHALL report conflicts and malformed files before writing. It SHALL not claim pre-existing entries or remove externally modified entries. Dry-run and doctor SHALL use the same plan and ownership checks without writing or executing hooks.

#### Scenario: Preserve existing configuration

- **WHEN** the target already contains unrelated Codex settings or hook approvals
- **THEN** apply preserves them while reconciling its own entries

#### Scenario: Preview and detect drift

- **WHEN** dry-run or doctor detects a stale, missing or conflicting entry
- **THEN** it reports the affected path and state key without modifying files

#### Scenario: Apply again

- **WHEN** the generated hooks and approved definitions have not changed
- **THEN** a repeated apply produces no changes to the hook state
