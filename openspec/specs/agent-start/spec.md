# Isolated agent start

**Contract version:** 1.0.0

## Purpose

Wrap native Codex and Claude CLI calls while selecting the code root, project-wide managed home, invocation path, and project environment. The syntax is `agentenv start <codex|claude> [NATIVE_ARGS...]`.

## Requirements

### Requirement: Resolve project home and invocation path separately

AgentEnv SHALL find the Git worktree root from the invocation directory. Without a Git worktree it SHALL use the nearest instruction directory, then the invocation directory. The managed home SHALL be keyed to the canonical code root and native agent, so root and path starts share project-wide plugins. The canonical invocation directory SHALL select the nearest configured project path for environment variables and skills. A start inside one configured project path SHALL run the native process from that path. A root start SHALL run at the repository root for cross-path coordination. Start SHALL validate installed Git skills from their recorded revision and local cache without fetching their sources.

A managed start SHALL validate the installed Marketplace revision and cached skill content without fetching a Git source. An unavailable remote SHALL not prevent starting a previously valid managed workspace. `apply` and `doctor` MAY fetch the declared ref to detect upstream changes; an edited or missing local cache SHALL still block start.

#### Scenario: Start from a monorepo project path

- **WHEN** `agentenv start codex resume` runs from `frontend/`
- **THEN** Codex runs at `frontend/`, receives `resume`, discovers nested skills and instructions, and uses the repository's managed Codex home

### Requirement: Wrap Codex with fixed isolation arguments

AgentEnv SHALL set `CODEX_HOME=$HOME/.agentenv/codex/$project_hash` and prepend `--no-daemon --disable daemon_auto_start` before all native arguments. `$project_hash` is the lowercase hexadecimal MD5 of the canonical UTF-8 repository root path.

#### Scenario: Forward Codex arguments

- **WHEN** the user runs `agentenv start codex resume --last`
- **THEN** the native argument sequence is `--no-daemon --disable daemon_auto_start resume --last`

### Requirement: Wrap Claude with isolated settings

AgentEnv SHALL set `CLAUDE_CONFIG_DIR=$HOME/.agentenv/claude/$project_hash`, `ENABLE_CLAUDEAI_MCP_SERVERS=false`, and `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. It SHALL prepend `--strict-mcp-config --setting-sources user` before all native arguments. A fresh managed Claude home SHALL contain no settings file, MCP servers, or plugins unless the manifest explicitly requires native Marketplace or plugin registration. Unexpected managed Claude settings SHALL fail diagnostics.

#### Scenario: Start Claude without configured integrations

- **WHEN** a project declares no marketplaces or plugins
- **THEN** Claude starts from a clean managed home with claude.ai connectors and nonessential syncing disabled

### Requirement: Apply project and path environment

Project environment variables SHALL apply first. Variables from the nearest configured project path containing the invocation directory SHALL override them. AgentEnv's isolation variables SHALL take precedence over manifest values. Native exit status SHALL be propagated. `start` MAY run without a registered workspace using the same root lookup and isolated home, without project-specific configuration.

#### Scenario: Module overrides project variable

- **WHEN** both project and selected path declare the same variable
- **THEN** the native agent receives the path value
