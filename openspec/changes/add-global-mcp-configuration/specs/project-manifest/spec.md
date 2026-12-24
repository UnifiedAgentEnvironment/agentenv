## ADDED Requirements

### Requirement: Declare project MCP servers at root

The manifest SHALL accept optional `project.mcpServers` entries at the
root. Each entry MAY set `enabled`, which defaults to true. Plugin server
overrides SHALL be stored in `project.pluginMcpServers`. Paths SHALL reject
MCP declarations. Both supported agent harnesses SHALL be available by
default.

#### Scenario: Configure a project server

- **WHEN** a project declares a stdio server with a command, arguments and environment variable names
- **THEN** Config and the parser preserve its shared definition
- **AND** Apply uses it for every configured agent at project root

#### Scenario: Edit a path

- **WHEN** a manifest places an MCP declaration under `project.paths`
- **THEN** validation reports that MCP servers must be configured at root

### Requirement: Validate portable MCP definitions

Every standalone MCP definition SHALL apply to all configured agents and
identify its transport as `stdio` or `http`. Stdio requires `command` and
supports `args`, `cwd` and `env`. HTTP requires `url` and supports `headers`,
`headersHelper` and `oauth`. Both transports support `toolTimeoutMs` and
native options under `claude` and `codex`. Project definitions may set
`enabled`.

#### Scenario: Convert environment references

- **WHEN** a header contains a whole-value `${NAME}` reference
- **THEN** Codex receives an `env_http_headers` entry using the variable name
- **AND** Claude receives the original header reference

#### Scenario: Reject unsupported settings

- **WHEN** a definition mixes transport fields or uses an unrepresentable
  Codex header template
- **THEN** validation reports the problem before writing native configuration

### Requirement: Configure portable MCP tool permissions

An MCP definition MAY include `permissions.allow` and `permissions.deny`
tool-name lists. Codex definitions MAY also set `permissions.defaultApproval`
to `auto`, `prompt`, `writes` or `approve`. The system SHALL convert these
fields to each agent's native configuration format.

#### Scenario: Convert tool permissions

- **WHEN** a definition lists allowed and denied tools
- **THEN** Codex receives `enabled_tools` and `disabled_tools`
- **AND** Claude receives qualified MCP permission rules under
  `.claude/settings.json`
