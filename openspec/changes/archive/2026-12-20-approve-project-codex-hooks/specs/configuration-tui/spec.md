## ADDED Requirements

### Requirement: Show effective project hook selections

Interactive project configuration SHALL show the effective hook selections for configured agents and scopes. Selecting an optional hook SHALL authorize its native configuration without a second per-agent approval. The editor SHALL preserve other hook and rule selections.

#### Scenario: Enable a hook

- **WHEN** a project lead enables an optional hook
- **THEN** the selection is recorded for its scope
- **AND** each applicable configured agent receives it on apply without a second approval

#### Scenario: Display a limitation

- **WHEN** an agent filter or native event support limits a hook
- **THEN** the editor or diagnostics identifies the affected agent and reason
