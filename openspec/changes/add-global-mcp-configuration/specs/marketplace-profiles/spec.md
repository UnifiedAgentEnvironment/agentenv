## ADDED Requirements

### Requirement: Select profile MCP servers at root

Profiles MAY contain a list of portable definitions in `mcpServers`.
Project-only activation fields are rejected. Config SHALL use Marketplace
trust defaults and save explicit selections, deselections and connection
snapshots. Apply SHALL use matching saved selections and current trust.
Path-only profiles SHALL NOT contribute MCP servers.

#### Scenario: Change a selected server

- **WHEN** a profile changes the command, endpoint, environment mapping or agent filter of a selected server
- **THEN** its old snapshot does not approve the new definition
- **AND** Config offers the new definition for review

#### Scenario: Remove trust or deselect a profile

- **WHEN** a source loses trust or a profile is deactivated
- **THEN** Apply stops using its automatic MCP selections or all of its selections respectively
- **AND** explicit choices for an active profile remain eligible after trust is removed
