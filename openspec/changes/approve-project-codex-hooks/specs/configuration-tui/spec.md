## ADDED Requirements

### Requirement: Review project Codex hook approvals

Interactive project configuration SHALL record a snapshot when a project lead explicitly approves an AI hook for Codex. The editor SHALL show the hook's event, matcher and commands for review and allow approval to be revoked. Existing selections without a snapshot and selections whose definitions changed SHALL be shown as requiring review for Codex trust. The editor SHALL preserve other hook and rule selections.

#### Scenario: Approve or review a hook

- **WHEN** a project lead approves a selected hook after reviewing its current definition
- **THEN** the private selection records the definition and its Marketplace, profile and scope identity
- **AND** saving preserves unrelated selections

#### Scenario: Review a changed or legacy selection

- **WHEN** a selected hook has changed or an existing selection contains only its ID
- **THEN** the editor offers review and approval of the current definition
- **AND** it does not mark the current definition as approved without that action

#### Scenario: Revoke approval

- **WHEN** the project lead revokes approval or deselects a hook
- **THEN** the corresponding snapshot is removed
