## ADDED Requirements

### Requirement: Select individual plugin MCP servers

AgentEnv SHALL discover MCP definitions in installed native plugins and
allow global per-server overrides. New servers follow native defaults.
Codex SHALL retain native plugin ownership and use plugin server policy
overrides. Claude strict mode requires copying selected definitions into
the generated project MCP file with distinct names.

#### Scenario: Select one server from a plugin

- **WHEN** a plugin supplies two servers and the project selects only one
- **THEN** the selected server is available to the applicable agent
- **AND** the plugin's other components remain available

#### Scenario: Migrate existing plugin servers

- **WHEN** an existing workspace adopts MCP selection
- **THEN** Claude servers skipped by the previous strict launch remain disabled
- **AND** existing Codex server opt-outs are preserved
