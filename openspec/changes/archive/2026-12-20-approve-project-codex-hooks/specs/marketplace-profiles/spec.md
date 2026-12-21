## ADDED Requirements

### Requirement: Resolve enabled hooks for Codex

AgentEnv SHALL resolve Codex hooks from project selections, including hooks of forced profiles and selected optional hooks. It SHALL respect the configured agents, hook filters and scope. The project selection SHALL authorize native configuration without a second per-hook approval.

#### Scenario: Enable a hook

- **WHEN** a selected hook applies to the configured Codex agent
- **THEN** AgentEnv renders the hook at its selected scope

#### Scenario: Apply a forced profile

- **WHEN** a forced profile provides a hook for the configured Codex agent
- **THEN** AgentEnv includes the hook without an additional selection

#### Scenario: Change a selected definition

- **WHEN** the current definition of an enabled hook changes
- **THEN** apply renders the new definition and its matching native trust state
- **AND** the preview reports the changed output
