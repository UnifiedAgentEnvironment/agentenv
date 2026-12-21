# Marketplaces and project-wide plugins

**Contract version:** 2.0.0

## Purpose

Register declared Marketplace sources, refresh unpinned sources on apply, and install plugins once per managed project and native agent. Plugins may contain MCP servers, hooks, and bundled skills; all of these are project-wide. Standalone skills and path scope are specified in [Standalone skills](../standalone-skills/spec.md).

## Requirements

### Requirement: Register applicable marketplaces

Native Marketplace registration SHALL use the `plugins` capability, enabled by default. AgentEnv SHALL use `agentenv` for profiles and Marketplace skills. Apply SHALL register each applicable source with the native agent CLI, record its native name, honor agent filters, and retain pinned or local native registrations at their configured source.

#### Scenario: Inspect and record available catalog contents

- **WHEN** the user opens a Marketplace in project configuration
- **THEN** the editor uses local or cached metadata, fetches missing data on source edits, and records only discovered `artefacts` on save
- **AND** local source aliases resolve to the same directory and native plugins are installed as whole plugins, including their bundled MCP servers

#### Scenario: Register an applicable native Marketplace

- **WHEN** Apply registers a Marketplace with optional revision and sparse selection
- **THEN** Codex receives supported `--ref` and `--sparse` options and Claude Code receives `source#ref`, `--sparse`, and `--scope user` as applicable
- **AND** if refresh fails, Apply warns and uses a verified local native registration when available, and blocks an unavailable required source with no local registration

#### Scenario: Refresh an unpinned Marketplace

- **WHEN** apply runs with a registered Git Marketplace that has no `ref`
- **THEN** AgentEnv asks the native agent to refresh that Marketplace before checking installed plugins

#### Scenario: Keep a selected Marketplace revision

- **WHEN** apply runs with a registered Git Marketplace that declares a `ref`
- **THEN** AgentEnv keeps the selected native Marketplace revision and does not request a refresh

#### Scenario: Native Marketplace name

- **WHEN** a configured source registers natively as `team-catalog`
- **THEN** `formatter@team-catalog` selects its native plugin

### Requirement: Install plugins once per project and agent

Apply SHALL use `codex plugin add` or `claude plugin install` for top-level plugins and store native registrations in the managed agent home shared by all starts for that project. Bundled skills SHALL stay project-wide. Path declarations SHALL reject plugins. AgentEnv SHALL leave native approval prompts to the agent.

#### Scenario: Catalog supplies an incompatible version

- **WHEN** a project requests `^1.4.0` and the native CLI installs `2.0.0`
- **THEN** apply fails and reports the requested and installed versions
- **AND** Apply and Doctor check exact and caret constraints against the installed plugin because the native installer does not select a plugin version

### Requirement: Keep registration retryable

AgentEnv SHALL record Marketplace and plugin state by managed project home. Repeating apply SHALL avoid reinstalling a verified declaration. A partial failure SHALL allow the next apply to retry unfinished work. Source changes or removals SHALL be surfaced rather than silently ignored.

#### Scenario: Run apply twice

- **WHEN** the same manifest is set up again after successful native registration
- **THEN** AgentEnv reuses the recorded compatible registration without adding the plugin again
