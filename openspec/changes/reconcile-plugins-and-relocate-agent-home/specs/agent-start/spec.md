## MODIFIED Requirements

### Requirement: Resolve project home and invocation path separately

Managed agents SHALL run from the selected checkout root. The canonical
invocation directory SHALL select the nearest configured path for environment
and skills. Every path SHALL share its project’s managed agent home under the
configuration directory’s `.agenthome/` tree. Apply and start SHALL add that
directory to local Git `info/exclude` when the config directory is a Git
worktree.

#### Scenario: Start with previously resolved local sources

- **WHEN** an agent starts in a previously configured workspace
- **THEN** start validates the installed Marketplace revision and cached skill content without fetching Git sources
- **AND** an unavailable remote does not prevent launch when local sources are valid, while an edited or missing local cache blocks launch
- **AND** `apply` and `doctor` may fetch the declared ref to check for changes

#### Scenario: Start from a monorepo project path

- **WHEN** `agentenv start codex resume` runs from `frontend/`
- **THEN** Codex runs from the code checkout root, receives `resume` and the environment selected by `frontend/`, and uses the configuration directory's managed Codex home

### Requirement: Wrap Codex with fixed isolation arguments

AgentEnv SHALL set `CODEX_HOME=<config-dir>/.agenthome/codex` and prepend
`--no-daemon --disable daemon_auto_start` before all native arguments.

#### Scenario: Forward Codex arguments

- **WHEN** the user runs `agentenv start codex resume --last`
- **THEN** the native argument sequence is `--no-daemon --disable daemon_auto_start resume --last`

### Requirement: Wrap Claude with isolated settings

AgentEnv SHALL set `CLAUDE_CONFIG_DIR=<config-dir>/.agenthome/claude`,
`ENABLE_CLAUDEAI_MCP_SERVERS=false`, and
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. It SHALL prepend
`--strict-mcp-config --setting-sources user` before all native arguments.
A fresh managed Claude home SHALL contain settings and plugins only as
required by the configured Marketplace defaults and native registrations.
Unexpected managed Claude settings SHALL fail diagnostics.

#### Scenario: Start Claude without configured integrations

- **WHEN** a project declares no marketplaces or plugins
- **THEN** Claude starts from a clean managed home with claude.ai connectors and nonessential syncing disabled

## ADDED Requirements

### Requirement: Migrate legacy managed homes safely

Apply SHALL migrate an identifiable AgentEnv-managed
`.agents/<native-agent>/` home to `.agenthome/<native-agent>/` before
reconciling native registrations. It SHALL preserve native data, permissions
and ownership state, coordinate concurrent operations, and verify the new
home. Start SHALL refuse an unresolved migration. Dry-run and Doctor SHALL
report migration needs without moving data.

#### Scenario: Migrate an existing home

- **WHEN** the legacy home is managed and the new destination is free
- **THEN** Apply moves the home recoverably and verifies its native registrations
- **AND** subsequent operations use only the new location

#### Scenario: Preserve unrelated repository files

- **WHEN** `.agents/` contains skills, Marketplace metadata or other repository files
- **THEN** Apply leaves those files and their applicable exclusions intact
- **AND** it does not remove the `.agents/` tree

#### Scenario: Conflicting or interrupted migration

- **WHEN** ownership is unclear, a destination is occupied, a path is unsafe, or migration fails
- **THEN** AgentEnv preserves the existing data and reports the affected paths and recovery action
- **AND** it does not merge homes or start an agent from an unresolved location

### Requirement: Require a reconciled managed home at start

Start SHALL verify the selected agent's managed plugin state using local
information. It SHALL report pending reconciliation and direct the user to
Apply when the state is stale. Start SHALL not install or uninstall plugins.

#### Scenario: Start after changing plugin declarations

- **WHEN** a selected agent has a missing or obsolete managed plugin
- **THEN** Start reports the drift and does not launch the native agent
