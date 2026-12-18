## ADDED Requirements

### Requirement: Resolve explicit Codex hook approvals

AgentEnv SHALL accept optional per-hook approval snapshots in private selections and SHALL preserve compatibility with selections containing only hook IDs. Approval identity SHALL include Marketplace source, profile, scope and hook ID. AgentEnv SHALL compare the current hook's event, matcher, commands and agent filter with the approved definition before granting Codex trust. A missing or changed snapshot SHALL prevent automatic trust and SHALL be reported with review guidance. Existing hook activation behavior SHALL remain available.

#### Scenario: Definition changes under the same ID

- **WHEN** a selected hook's command, event, matcher or agent filter changes after approval
- **THEN** the previous snapshot does not approve the new definition
- **AND** AgentEnv reports that the hook requires review

#### Scenario: Resolve an eligible hook

- **WHEN** a selected hook has a matching approval and includes the configured Codex agent
- **THEN** AgentEnv makes it eligible for Codex trust at the selected scope

#### Scenario: Forced and legacy hooks

- **WHEN** a forced hook has no explicit approval or a legacy selection contains only an ID
- **THEN** AgentEnv retains the existing activation behavior without granting automatic Codex trust
