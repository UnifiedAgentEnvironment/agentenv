## MODIFIED Requirements

### Requirement: Compose instructions and assets

Optional `instructions.md` beside `profile.yaml` SHALL contribute shared
instructions once at the selected scope. Profile `assets` SHALL be safe
relative paths copied to managed checkout storage and exposed to hooks through
`AGENTENV_PROFILE_ROOT`. Unmodified owned outputs SHALL be removed after
deselection. Native settings remain agent-specific.

#### Scenario: Apply shared profile instructions

- **WHEN** a selected profile supplies `instructions.md`
- **THEN** its text contributes once to the shared instructions at that scope
- **AND** existing profile activation and ordering rules determine inclusion

#### Scenario: Migrate legacy instructions

- **WHEN** a profile contains legacy agent-specific instruction files or a
  legacy shared `AGENTS.md` beside `profile.yaml`
- **THEN** AgentEnv reports the files and explains how to migrate their content
  to `instructions.md`
- **AND** it does not silently merge or discard differing instructions
