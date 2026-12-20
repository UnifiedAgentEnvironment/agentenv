## ADDED Requirements

### Requirement: Resolve enabled hooks for Claude Code

AgentEnv SHALL resolve Claude Code hooks from the project's effective selections, including hooks of forced profiles and selected optional hooks. It SHALL respect agent filters and scope. The project selection SHALL authorize configuration without a second per-hook approval.

#### Scenario: Enable a scoped hook

- **WHEN** a selected hook applies to Claude Code at a configured project path
- **THEN** AgentEnv renders the hook with that scope
- **AND** the wrapper limits execution to the selected scope

#### Scenario: Apply a forced profile

- **WHEN** a forced profile provides a hook for the configured Claude Code agent
- **THEN** AgentEnv includes the hook without an additional selection

#### Scenario: Unsupported hook

- **WHEN** an enabled hook cannot be represented for Claude Code
- **THEN** AgentEnv reports the affected hook and reason
