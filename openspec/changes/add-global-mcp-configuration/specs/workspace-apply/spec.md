## ADDED Requirements

### Requirement: Reconcile selected MCP servers

Apply SHALL resolve root project definitions, eligible profile selections
and plugin selections for each applicable agent. Claude standalone and
selected plugin definitions SHALL be written to `.mcp.json`. Claude
server approvals and tool rules SHALL be reconciled in project
`.claude/settings.json`. Codex standalone definitions, tool policies and
plugin policy overrides SHALL be written to `.codex/config.toml`.

#### Scenario: Render a selected HTTP or stdio server

- **WHEN** a selected definition applies to an agent
- **THEN** Apply renders its transport and environment references in the native format
- **AND** it expands repository placeholders

### Requirement: Preserve owned MCP output

Apply SHALL track ownership of generated entries, preserve unrelated
settings, remove unchanged owned output and report conflicting edits.
Dry run SHALL use the same reconciliation logic without writing.

#### Scenario: Repeat Apply

- **WHEN** the same selections are applied twice
- **THEN** the second run makes no changes
