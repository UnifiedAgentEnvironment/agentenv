## ADDED Requirements

### Requirement: Supply configured Codex hook trust at start

For Codex versions that ignore project-layer hook state, a managed start SHALL supply session-level trust entries for enabled generated hooks. AgentEnv SHALL verify the entries against private project selections and generated hook definitions before passing them to Codex. It SHALL preserve native project trust checks, avoid blanket trust bypasses, and leave global Codex settings unchanged.

#### Scenario: Start with enabled generated hooks

- **WHEN** a managed Codex start finds matching project selections and generated hook definitions
- **THEN** AgentEnv passes the corresponding native state entries as session overrides
- **AND** unrelated hooks receive no override

#### Scenario: Detect a modified checkout

- **WHEN** the generated hook file does not match the project selection and rendered definition
- **THEN** AgentEnv does not pass trust for that hook
- **AND** it stops the managed start and reports the required apply action

#### Scenario: Launch Codex directly

- **WHEN** Codex is launched outside AgentEnv on a version that ignores project hook state
- **THEN** the documentation explains that native approval may still be required
