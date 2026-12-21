## ADDED Requirements

### Requirement: Show effective Claude Code hook selections

Interactive project configuration SHALL show the hooks enabled for each configured agent and scope. Selecting or deselecting an optional hook SHALL be the project approval for its native configuration. The editor SHALL preserve other agent, profile and rule selections.

#### Scenario: Enable a hook

- **WHEN** a project lead enables an optional hook for the project
- **THEN** the selection is recorded for its scope
- **AND** each applicable configured agent receives it on apply without a second approval

#### Scenario: Review effective hooks

- **WHEN** a profile or agent filter limits a hook's applicability
- **THEN** the editor shows the effective selection and any unsupported agent mapping
