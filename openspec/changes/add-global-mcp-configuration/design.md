# Design

## MCP format

The portable format and native conversions are documented in
[MCP configuration format](mcp-format-design.md).

## Scope

MCP servers are global. Project paths inherit root settings and cannot
declare their own servers. Profiles contribute MCP definitions only when
selected at the project root. Profile selections follow Marketplace trust
and record the full connection definition for review after changes.

## Portable configuration

`project.mcpServers` and profile `mcpServers` contain shared definitions
with `id`, `type`, transport-specific fields, optional OAuth, and native
Claude and Codex options. Environment and header references use `${NAME}`.
Project definitions may set `enabled`. The legacy `agents`, `envVars` and
`headerEnv` fields are accepted for migration where they do not broaden access.

`project.pluginMcpServers` records optional overrides by plugin selector and
server key. New servers follow native defaults. Existing Claude servers were
skipped by the previous strict launch, so migration records them as disabled.
Existing Codex server policies are read during migration.

## Native output

Claude starts with `--strict-mcp-config`, `--mcp-config <project-dir>/.mcp.json`
and `--settings '{"disableClaudeAiConnectors": true}'`. The setting sources
are user and project so that the isolated home defaults and project hooks
are loaded. Strict mode skips plugin MCPs. Apply copies selected plugin
definitions into the generated file with distinct names and resolves
plugin root and data paths. Native tool names can consequently change.

Codex starts with `--disable apps`. Standalone definitions are written to
`.codex/config.toml`; plugin server policies use native plugin overrides.
The isolated Codex home contains sandbox, approval, writable root and
project trust defaults. The isolated Claude home contains permission and
sandbox defaults. AgentEnv manages these keys.

Reconciliation retains unrelated native entries, records ownership and
reports conflicting edits. Native trust and authentication still apply.
