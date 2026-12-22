# Isolated agent start

**Contract version:** 2.0.0

## Purpose

Wrap native Codex and Claude CLI calls while selecting the code root, project-wide managed home, invocation path, and project environment. The syntax is `agentenv start <codex|claude> [NATIVE_ARGS...]`.

## Requirements

### Requirement: Resolve project home and invocation path separately

Managed agents SHALL run from the selected checkout root. The canonical
invocation directory SHALL select the nearest configured path for environment
and skills. Every path SHALL share its project’s runtime home under the
configuration directory’s `.agentenv/.homedirs/` tree.

#### Scenario: Start with previously resolved local sources

- **WHEN** an agent starts in a previously configured workspace
- **THEN** start validates the installed Marketplace revision and cached skill content without fetching Git sources
- **AND** an unavailable remote does not prevent launch when local sources are valid, while an edited or missing local cache blocks launch
- **AND** `apply` and `doctor` may fetch the declared ref to check for changes

#### Scenario: Start from a monorepo project path

- **WHEN** `agentenv start codex resume` runs from `frontend/`
- **THEN** Codex runs from the code checkout root, receives `resume` and the environment selected by `frontend/`, and uses the configuration directory's managed Codex home

### Requirement: Store native settings and ownership in project locations

AgentEnv SHALL write native settings and plugin declarations to the target’s
`.codex/` and `.claude/` directories. Ownership records SHALL live under
`.agentenv/.states/`. Apply and Start SHALL exclude runtime and ownership
directories through local Git `info/exclude` when the config directory is a
Git worktree.

#### Scenario: Start a Git-backed workspace

- **WHEN** a managed agent starts in a Git-backed configuration
- **THEN** native project settings are read from the target and runtime paths remain locally excluded

### Requirement: Wrap Codex with fixed isolation arguments

AgentEnv SHALL set `CODEX_HOME=<config-dir>/.agentenv/.homedirs/codex` and prepend
`--no-daemon --disable daemon_auto_start` before all native arguments.

#### Scenario: Forward Codex arguments

- **WHEN** the user runs `agentenv start codex resume --last`
- **THEN** the native argument sequence is `--no-daemon --disable daemon_auto_start resume --last`

### Requirement: Wrap Claude with isolated settings

AgentEnv SHALL set `CLAUDE_CONFIG_DIR=<config-dir>/.agentenv/.homedirs/claude`,
`ENABLE_CLAUDEAI_MCP_SERVERS=false`, and
`CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. It SHALL prepend
`--strict-mcp-config --setting-sources project` before all native arguments.
Managed Claude settings, when present, SHALL be JSON objects. AgentEnv SHALL
preserve unrelated settings and leave verification of individual parameters
to the team managing the configuration.

#### Scenario: Start Claude without configured integrations

- **WHEN** a project declares no marketplaces or plugins
- **THEN** Claude starts from a clean managed home with claude.ai connectors and nonessential syncing disabled

### Requirement: Apply project and path environment

Project environment variables SHALL apply first. Variables from the nearest configured project path containing the invocation directory SHALL override them. AgentEnv's isolation variables SHALL take precedence over manifest values. Native exit status SHALL be propagated.

#### Scenario: Module overrides project variable

- **WHEN** both project and selected path declare the same variable
- **THEN** the native agent receives the path value

### Requirement: Resolve the Spec Kit initialization directory

When Spec Kit is enabled, AgentEnv SHALL set `SPECIFY_INIT_DIR` to the canonical specification owner root for every agent start, including starts from configured project paths.

#### Scenario: Start with private Spec Kit

- **WHEN** an agent starts in a Dual Repository workspace with Spec Kit in Config
- **THEN** `SPECIFY_INIT_DIR` points to the config directory

#### Scenario: Start with Spec Kit alongside code

- **WHEN** an agent starts in a Dual Repository workspace with Spec Kit in Code or a Single Repository workspace using Spec Kit
- **THEN** `SPECIFY_INIT_DIR` points to the target root, which is also the config directory in Single Repository

### Requirement: Start only under the registered layout and location

AgentEnv SHALL verify both effective manifest fields against the workspace registration before starting a native agent. A pending relocation recovery SHALL prevent launch.

#### Scenario: Start after changing the manifest layout by hand

- **WHEN** the effective layout in the manifest differs from the registered layout
- **THEN** start reports the mismatch and returns before launching the agent

#### Scenario: Start during an unresolved specification relocation

- **WHEN** the specification location differs from the registration or a previous move requires recovery
- **THEN** start reports the mismatch or recovery and returns before launching the agent

### Requirement: Start with the project's configured native hooks

Managed start SHALL verify enabled project hooks against the managed files before launching the selected agent. For Codex versions that load trust state from user or session layers, AgentEnv SHALL supply verified state for managed hooks as session overrides. The isolated Claude launch SHALL read verified hook entries from the target’s `.claude/settings.json`. Native workspace trust and managed policy still apply to both harnesses.

#### Scenario: Start with equivalent hook selections

- **WHEN** the same selected hook applies to Codex and Claude Code and both support its native mapping
- **THEN** each managed launch uses the native configuration derived from that selection
- **AND** AgentEnv does not grant trust to unrelated hooks or write global agent settings

#### Scenario: A managed hook is modified outside AgentEnv

- **WHEN** generated hooks or owned approval entries no longer match their recorded state
- **THEN** start reports the drift and does not launch with the changed hook configuration

### Requirement: Keep native configuration in the target checkout

AgentEnv SHALL leave the native homes for runtime data and SHALL migrate
previously managed settings and rules into the target’s native directories on
Apply. It SHALL preserve unrelated settings and retain migration backups.
Codex options restricted to user or session scope SHALL be supplied as
session overrides from configured project values.

#### Scenario: Start after upgrading an existing managed home

- **WHEN** legacy settings remain in a managed home
- **THEN** Start asks for Apply to migrate the settings first

### Requirement: Require reconciled plugin state at start

Start SHALL verify the selected agent's managed plugin state using local
information. It SHALL report pending reconciliation and direct the user to
Apply when the state is stale. Start SHALL not install or uninstall plugins.

#### Scenario: Start after changing plugin declarations

- **WHEN** a selected agent has a missing or obsolete managed plugin
- **THEN** Start reports the drift and does not launch the native agent
