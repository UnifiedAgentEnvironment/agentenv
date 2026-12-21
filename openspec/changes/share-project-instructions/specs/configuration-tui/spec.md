## MODIFIED Requirements

### Requirement: Edit project settings

Project Settings SHALL expose Information (ID, Name, Version, Project Layout), Repository, Specification, Agents, and Environment variables in that order. A blank row SHALL precede Project Layout and Target Directory. Single Repository SHALL omit Repository and show the derived target in Information. Tab navigation SHALL use 40 characters and the form SHALL occupy the remaining width.

#### Scenario: Use the settings form

- **WHEN** the user opens a Project Settings section
- **THEN** the detail pane aligns settings and values, edits Information fields, toggles Boolean values with Space, and allows environment variables to be added, removed, and edited by key and value
- **AND** scalar Information and Repository fields enter edit mode in their existing rows and keep the cursor visible while editing
- **AND** directory browsers occupy the form column and return to it after selection or cancellation
- **AND** Environment variables appear in a Key and Value table with Add variable below it
- **AND** Specification leaves a blank row after Specification Location and displays Arc42, ADR, Project, and Spec-Driven in a table with a Path column
- **AND** Space toggles enablement and Enter opens a documentation path or the Spec-Driven selection

#### Scenario: Select a specification framework

- **WHEN** the user selects None, openspec, or spec-kit for Spec-Driven
- **THEN** the Path column displays no path, `openspec`, or `specs` respectively
- **AND** the framework path cannot be edited independently

#### Scenario: Configure a split repository source or target

- **WHEN** the user edits Repository in a split layout
- **THEN** Repository Type offers GitHub, remote Git, and local sources, with text input for Git Source and a directory browser for local Source
- **AND** the Target Directory browser supports directory creation and checkout preparation for Git sources, with optional unset fields such as `ref` omitted from the saved YAML
- **AND** the local Source determines the read-only target immediately and requires no checkout preparation
- **AND** target paths remain machine-local and Project Paths selection is constrained to the target

#### Scenario: Configure shared instructions and agents

- **WHEN** the user highlights Agents
- **THEN** the tree lists General first, followed by supported agents and their activation state
- **AND** General contains the shared
  `.agentenv/agents/AGENTS.md` file
- **AND** individual agents retain Activate and Settings controls
- **AND** the shared file uses the multiline preview and editor with the
  existing focus, scrolling and save/discard behavior
- **AND** long lines soft-wrap in the editor without inserting line breaks

#### Scenario: Save or discard agent files

- **WHEN** the user edits native agent settings or shared instructions
- **THEN** the editor targets the shared file or the corresponding
  `config.toml` or `settings.json` in the agent directory
- **AND** it validates edited settings in the native format before saving
- **AND** Claude Code settings validate against the bundled strict settings schema
- **AND** F2, Save & Exit, and Save & Apply persist changed files with the
  manifest, while Exit without Saving discards pending changes

#### Scenario: Configure Project documentation

- **WHEN** the user opens Specification
- **THEN** Project appears alongside Arc42 and ADR with enablement and path
- **AND** the default path is `docs/project`
- **AND** the existing directory browser and path validation apply

#### Scenario: Configure two repositories

- **WHEN** the user selects either split layout
- **THEN** Repository is the second section and its source and target controls are available before Specification
