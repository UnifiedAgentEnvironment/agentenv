## MODIFIED Requirements

### Requirement: Install plugins once per project and agent

Apply SHALL reconcile the applicable top-level project plugin declarations
against AgentEnv-owned installations in the isolated native agent home.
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
- **THEN** Apply uninstalls that plugin from the agent's managed home
- **AND** reordering declarations does not reinstall unchanged plugins
- **AND** other plugins, settings and the managed home remain intact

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
