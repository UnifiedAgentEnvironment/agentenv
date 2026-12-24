## ADDED Requirements

### Requirement: Diagnose MCP configuration and activation

Doctor and Apply dry runs SHALL compare generated MCP configuration with
the selected definitions and ownership records. They SHALL report conflicting
or unavailable entries without starting MCP server commands. Profile
selection warnings SHALL identify changed snapshots for review in Config.

#### Scenario: Report changed managed output

- **WHEN** a managed MCP entry was changed outside AgentEnv
- **THEN** Doctor reports the conflicting entry and requests review
- **AND** Apply preserves the conflicting data

#### Scenario: Review a changed profile definition

- **WHEN** a selected profile MCP definition changes
- **THEN** the old selection does not authorize the new connection
- **AND** Config can record a new selection
