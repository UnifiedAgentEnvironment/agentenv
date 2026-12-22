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

Apply SHALL reconcile the applicable top-level project plugin declarations
against AgentEnv-owned project registrations and native installations.
It SHALL use native plugin commands for installation and removal. Bundled
skills SHALL stay project-wide. Path declarations SHALL reject plugins.
AgentEnv SHALL leave native approval prompts to the agent.

#### Scenario: Catalog supplies an incompatible version

- **WHEN** a project requests `^1.4.0` and the native CLI installs `2.0.0`
- **THEN** Apply fails and reports the requested and installed versions
- **AND** the actual installation remains recorded for retry or removal
- **AND** Apply and Doctor check exact and caret constraints against the installed plugin

#### Scenario: Remove or reorder declarations

- **WHEN** a managed plugin is removed from the project or no longer applies to an agent
- **THEN** Apply uninstalls that plugin from the project’s native registrations
- **AND** reordering declarations does not reinstall unchanged plugins
- **AND** other plugins, settings and runtime data remain intact

#### Scenario: Change a version constraint

- **WHEN** the installed version satisfies the new constraint
- **THEN** Apply records the new constraint without reinstalling
- **WHEN** the installed version does not satisfy the new constraint
- **THEN** Apply attempts a supported native update or controlled reinstall
- **AND** it verifies the result and reports any remaining mismatch

#### Scenario: A managed installation is missing

- **WHEN** a recorded plugin is absent from the native home but still declared
- **THEN** Apply installs and verifies it again
- **WHEN** the plugin is absent and no longer declared
- **THEN** Apply retires the stale record without uninstalling anything

#### Scenario: An installation is not owned

- **WHEN** a native installation has no reliable AgentEnv ownership record
- **THEN** Apply preserves it and reports a conflict if it blocks a declaration
- **AND** an installation from another scope or home is never removed

### Requirement: Keep registration retryable

AgentEnv SHALL record Marketplace and plugin state by managed project home.
Apply SHALL persist verified progress per operation and recover or report
ambiguous outcomes after interruption. Repeating Apply SHALL avoid changing
verified installations. A failed operation SHALL retain sufficient state for
retry. AgentEnv SHALL preserve unrelated native installations and settings.

#### Scenario: Run apply twice

- **WHEN** the same manifest is applied again after successful registration
- **THEN** AgentEnv reuses the recorded compatible registration without adding the plugin again

#### Scenario: A native operation or state write fails

- **WHEN** an installation or removal fails, or the process stops after a native change
- **THEN** the next Apply checks native state and recorded intent before retrying
- **AND** it reports an ambiguous outcome without deleting unowned data

#### Scenario: Remove a plugin and its Marketplace together

- **WHEN** an owned plugin and its source are both removed from the manifest
- **THEN** Apply removes the owned plugin before retiring the owned Marketplace
- **AND** it preserves unrelated installations if native Marketplace removal could affect them

#### Scenario: Change a Marketplace source

- **WHEN** a managed plugin's Marketplace source or revision changes
- **THEN** Apply verifies the source of the installed plugin and reconciles the affected installation
- **AND** it reports a conflict when the new source cannot be prepared safely

#### Scenario: Disable an agent

- **WHEN** an agent with managed plugins is removed from the project
- **THEN** Apply removes its owned plugins without deleting its home
- **AND** it reports incomplete cleanup if the required native CLI is unavailable
