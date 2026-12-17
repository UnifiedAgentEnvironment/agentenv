# Isolated agent start

**Contract version:** 2.0.0

## Purpose

Wrap native Codex and Claude CLI calls while selecting the code root, project-wide managed home, invocation path, and project environment. The syntax is `agentenv start <codex|claude> [NATIVE_ARGS...]`.

## Requirements

### Requirement: Resolve project home and invocation path separately

AgentEnv SHALL use the loaded or selected workspace's code checkout as the native process working directory. The canonical invocation directory SHALL select the nearest configured project path for environment variables and skills. Starts from the checkout root and from configured paths SHALL share one home per agent under the private configuration directory's `.agents/` tree. Apply and start SHALL add that directory to the configuration worktree's local Git `info/exclude` before using it.

A managed start SHALL validate the installed Marketplace revision and cached skill content without fetching a Git source. An unavailable remote SHALL not prevent starting a previously valid managed workspace. `apply` and `doctor` MAY fetch the declared ref to detect upstream changes; an edited or missing local cache SHALL still block start.

#### Scenario: Start from a monorepo project path

- **WHEN** `agentenv start codex resume` runs from `frontend/`
- **THEN** Codex runs from the code checkout root, receives `resume` and the environment selected by `frontend/`, and uses the configuration directory's managed Codex home

### Requirement: Wrap Codex with fixed isolation arguments

AgentEnv SHALL set `CODEX_HOME=<config-dir>/.agents/codex` and prepend `--no-daemon --disable daemon_auto_start` before all native arguments.

#### Scenario: Forward Codex arguments

- **WHEN** the user runs `agentenv start codex resume --last`
- **THEN** the native argument sequence is `--no-daemon --disable daemon_auto_start resume --last`

### Requirement: Wrap Claude with isolated settings

AgentEnv SHALL set `CLAUDE_CONFIG_DIR=<config-dir>/.agents/claude`, `ENABLE_CLAUDEAI_MCP_SERVERS=false`, and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. It SHALL prepend `--strict-mcp-config --setting-sources user` before all native arguments. A fresh managed Claude home SHALL contain settings and plugins only as required by the configured Marketplace defaults and native registrations. Unexpected managed Claude settings SHALL fail diagnostics.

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
