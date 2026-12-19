# Marketplaces and project-wide plugins

**Contract version:** 2.0.0

## Purpose

Register declared Marketplace sources, refresh unpinned sources on apply, and install plugins once per managed project and native agent. Plugins may contain MCP servers, hooks, and bundled skills; all of these are project-wide. Standalone skills and path scope are specified in [Standalone skills](../standalone-skills/spec.md).

## Requirements

### Requirement: Register applicable marketplaces

An applicable Marketplace has its `plugins` capability enabled, which defaults to enabled. Agent defaults, profiles and Marketplace skills require `agentenv`. Artifact kinds describe catalog contents and are not configurable. MCP servers bundled in native plugins are managed by the native agent.

The configuration TUI SHALL refresh the catalog when a Marketplace setting changes and show only enabled profiles, plugins, and skills. Native plugins are registered as whole plugins; their bundled contents remain managed by the native agent.

Catalog discovery SHALL resolve local paths before comparing paths, including temporary directories reached through aliases. The editor SHALL record only discovered artifact kinds in `artefacts` when saving. It SHALL NOT offer artifact kinds as toggle settings or treat MCP servers as separately installable plugins.

Apply SHALL register each applicable Marketplace with the native agent CLI and record the native name returned by that CLI. Codex SHALL receive supported `--ref` and `--sparse` options. Claude SHALL receive `source#ref`, `--sparse`, and `--scope user` as applicable. A Marketplace restricted by `agents` SHALL apply only to those agents.

Apply SHALL attempt to refresh each already registered Git Marketplace without a `ref` through the native agent CLI when its source is reachable. A `ref` in the Marketplace declaration or source SHALL keep the native Marketplace at that selected revision. Local Marketplace sources SHALL be read from their existing path without a native refresh. Apply SHALL not refresh pinned or local native Marketplaces. A failed fetch or native refresh SHALL warn and retain the verified local native registration. A required offline native Marketplace with no local registration SHALL block apply.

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

Apply SHALL invoke `codex plugin add` or `claude plugin install` for plugins in top-level `plugins`, using one managed home per configuration directory and agent under `.agents/<agent>/`. Native Marketplace and plugin registration records SHALL live in the corresponding agent home. The same managed home SHALL be used when starting from any configured project path. Path declarations SHALL NOT accept plugins. Bundled plugin skills SHALL remain project-wide.

AgentEnv SHALL NOT automatically approve native confirmation prompts. Neither native install command selects a plugin version. An optional exact or caret Semver constraint SHALL be checked against the installed native version after installation and during diagnostics. A mismatch SHALL fail with guidance to apply the plugin or Marketplace, pin a compatible Marketplace ref, or change the constraint. The native CLI may already have installed the incompatible version.

#### Scenario: Catalog supplies an incompatible version

- **WHEN** a project requests `^1.4.0` and the native CLI installs `2.0.0`
- **THEN** apply fails and reports the requested and installed versions

### Requirement: Keep registration retryable

AgentEnv SHALL record Marketplace and plugin state by managed project home. Repeating apply SHALL avoid reinstalling a verified declaration. A partial failure SHALL allow the next apply to retry unfinished work. Source changes or removals SHALL be surfaced rather than silently ignored.

#### Scenario: Run apply twice

- **WHEN** the same manifest is set up again after successful native registration
- **THEN** AgentEnv reuses the recorded compatible registration without adding the plugin again
