# Spec Delta

## MODIFIED Requirements

### Requirement: Merge agent default configuration

An opted-in profile MAY provide native settings at `agents/codex/config.toml` or `agents/claude-code/settings.json` beside `profile.yaml`. AgentEnv SHALL merge settings from forced and root-selected profiles into the corresponding managed home. It SHALL use Marketplace declaration order and profile catalog order, then apply project settings with highest precedence. Path-only profile settings SHALL be skipped and reported because the managed home is shared across paths.

AgentEnv SHALL apply optional project settings in `.agentenv/agents/codex/config.toml` and `.agentenv/agents/claude-code/settings.json` after profile settings. JSON objects and TOML tables SHALL merge recursively. Arrays and scalars at matching keys SHALL be replaced, and unrelated keys SHALL be preserved. Project directory placeholders SHALL be expanded in profile and project settings before merging. Existing native ownership and command-rule reconciliation SHALL remain intact.

#### Scenario: Merge root profile settings

- **WHEN** multiple active root profiles and the project provide settings for an agent
- **THEN** AgentEnv merges the profiles in documented order and applies project settings last
- **AND** unrelated native settings remain intact

#### Scenario: Skip path-only native settings

- **WHEN** an optional profile is selected only for a project path and provides native settings
- **THEN** AgentEnv reports the skipped settings without applying them to the shared agent home

#### Scenario: Detect legacy Marketplace defaults

- **WHEN** a Marketplace contains legacy `.agentenv/agents/<agent-id>/` settings
- **THEN** AgentEnv reports that the files must be moved to the profiles that provide them

### Requirement: Compose instructions and assets

Profile instructions in `agents/codex/AGENTS.md` and `agents/claude-code/CLAUDE.md` SHALL contribute only to the matching agent at the selected scope. Profile `assets` SHALL be safe relative paths copied to managed checkout storage and exposed to hooks through `AGENTENV_PROFILE_ROOT`. Unmodified owned outputs SHALL be removed after deselection.

#### Scenario: Keep agent instructions separate

- **WHEN** a selected profile supplies different Codex and Claude Code instructions
- **THEN** each agent receives only its own profile instructions at the selected scope

#### Scenario: Migrate a shared snippet

- **WHEN** a profile contains a legacy `AGENTS.md` beside `profile.yaml`
- **THEN** AgentEnv reports that it must be moved into the appropriate `agents/<agent-id>/` directory
