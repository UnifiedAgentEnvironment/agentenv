## ADDED Requirements

### Requirement: Generate enabled Claude hooks in native settings

Apply SHALL render all applicable enabled Claude Code hooks in `<targetdir>/.claude/settings.json` and the managed Claude home's `settings.json`. It SHALL use native event groups and command handlers with the scoped wrapper. It SHALL not invent a native approval hash or require a second per-hook approval.

#### Scenario: Generate selected hooks

- **WHEN** an enabled hook applies to the configured Claude Code agent
- **THEN** both settings outputs contain the corresponding native hook definition
- **AND** the managed home is ready for the isolated Claude start

#### Scenario: Disable a hook

- **WHEN** the project deselects a hook
- **THEN** apply removes its unchanged AgentEnv-owned entries from both outputs

### Requirement: Reconcile Claude hook entries safely

AgentEnv SHALL preserve unrelated settings and pre-existing hooks. It SHALL track entries it adds in local state, report conflicting or malformed settings before writing, and avoid duplicate entries. Dry-run and doctor SHALL use the same plan without writing or executing hooks.

#### Scenario: Preserve native settings

- **WHEN** existing settings contain permissions or unrelated hooks
- **THEN** apply preserves them and adds only missing managed entries

#### Scenario: Repeat apply

- **WHEN** selections and settings are unchanged
- **THEN** apply makes no changes to the hook entries
