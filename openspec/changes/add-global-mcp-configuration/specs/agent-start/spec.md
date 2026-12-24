## MODIFIED Requirements

### Requirement: Wrap Claude with isolated settings

AgentEnv SHALL set `CLAUDE_CONFIG_DIR` to the isolated Claude home,
`ENABLE_CLAUDEAI_MCP_SERVERS=false` and
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. It SHALL prepend
`--strict-mcp-config`, `--setting-sources user,project` and
`--settings '{"disableClaudeAiConnectors": true}'`. For a registered
workspace it SHALL also supply `--mcp-config <project-dir>/.mcp.json`.

#### Scenario: Start Claude without configured integrations

- **WHEN** a project declares no marketplaces or plugins
- **THEN** Claude starts from the managed home with connectors and nonessential syncing disabled

#### Scenario: Start Claude with selected servers

- **WHEN** a registered project starts Claude with standalone or plugin MCP selections
- **THEN** Claude reads the generated project MCP file

### Requirement: Wrap Codex with fixed isolation arguments

AgentEnv SHALL set `CODEX_HOME` to the isolated home and prepend
`--no-daemon --disable daemon_auto_start --disable apps` before native arguments.

#### Scenario: Forward Codex arguments

- **WHEN** the user runs `agentenv start codex resume --last`
- **THEN** the native argument sequence includes the fixed isolation flags followed by `resume --last`

## ADDED Requirements

### Requirement: Require reconciled MCP selections at start

Start SHALL compare selected MCP definitions with managed native output.
It SHALL require Apply when owned output is out of date or conflicts.

#### Scenario: Start after changing a selection

- **WHEN** the project changes an MCP selection after Apply
- **THEN** Start asks the user to run Apply before launching the agent
