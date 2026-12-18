## ADDED Requirements

### Requirement: Supply verified Codex hook trust at start

For Codex versions that ignore project-layer hook state, a managed start SHALL supply session-level trust entries for the approved generated hooks. AgentEnv SHALL verify the entries against private approvals and the generated hook definitions before passing them to Codex. It SHALL preserve native project trust checks, avoid blanket trust bypasses, and leave global Codex settings unchanged.

#### Scenario: Start with approved generated hooks

- **WHEN** a managed Codex start finds matching private approvals and generated hook definitions
- **THEN** AgentEnv passes the corresponding native state entries as session overrides
- **AND** unrelated hooks receive no override

#### Scenario: Detect modified hooks before launch

- **WHEN** the generated hook file or private definition no longer matches the approved state
- **THEN** AgentEnv does not pass trust for that hook
- **AND** it reports the required apply or review action

#### Scenario: Launch Codex directly

- **WHEN** Codex is launched outside AgentEnv on a version that ignores project hook state
- **THEN** the documentation explains that native approval may still be required
