# Spec Delta

## ADDED Requirements

### Requirement: Select Marketplace configuration mode

`agentenv config --marketplace DIR` SHALL open the interactive editor for `DIR/.agentenv/marketplace.yaml`. `DIR` SHALL identify an existing Marketplace root. This mode SHALL be mutually exclusive with a project directory and `--target`.

#### Scenario: Open a Marketplace without a project

- **WHEN** a user runs `agentenv config --marketplace DIR`
- **THEN** the TUI opens without loading or creating `project.yaml`
- **AND** no workspace registration or apply operation is required

#### Scenario: Invalid mode arguments

- **WHEN** `--marketplace` has no directory, or is combined with a project directory or `--target`
- **THEN** the command reports a usage error without modifying files

#### Scenario: Invalid Marketplace directory

- **WHEN** `DIR` does not exist or is not a directory
- **THEN** the command reports the invalid path without creating files

#### Scenario: Keep project configuration unchanged

- **WHEN** a user runs `agentenv config` without `--marketplace`
- **THEN** the existing project configuration workflow remains available

### Requirement: Navigate Marketplace settings and profiles

The Marketplace editor SHALL use the project TUI's navigation and focus conventions. Its top-level tabs SHALL be **Marketplace Settings** and **Profiles**. Marketplace Settings SHALL contain Information for the catalog ID, name, and read-only API version.

#### Scenario: Browse profiles

- **WHEN** the user opens Profiles and expands a profile
- **THEN** a tree analogous to Path Configuration shows Relative Path, Information, Agents, Command Rules, AI Hooks, and Git Hooks
- **AND** Left and Esc collapse the tree or return to the previous level

#### Scenario: Manage profile declarations

- **WHEN** the user adds, edits, removes, or reorders a profile
- **THEN** the editor updates the catalog draft in order
- **AND** Relative Path shows the profile directory relative to `.agentenv/`
- **AND** removing a declaration does not delete its files

### Requirement: Edit profile information and agent files

The profile Information view SHALL expose ID, Name, Description, Tags, and Activation. Agents SHALL use the project editor's Activate, Instructions, and Settings controls, targeting the selected profile's `agents/<agent-id>/` directory. Agent activation controls the presence of these files and SHALL leave project agent activation unchanged.

#### Scenario: Edit agent-specific files

- **WHEN** the user selects Codex or Claude Code under a profile's Agents section
- **THEN** the editor offers Instructions and Settings for that agent
- **AND** Codex uses `AGENTS.md` and `config.toml` while Claude Code uses `CLAUDE.md` and `settings.json`
- **AND** previews and text editing follow the project agent editor's conventions

#### Scenario: Deactivate profile agent files

- **WHEN** the user deactivates an agent with existing profile files
- **THEN** the editor confirms removal of its instruction and settings files on save
- **AND** other files, hooks, and command rules remain unchanged

#### Scenario: Edit profile rules and hooks

- **WHEN** the user opens Command Rules, AI Hooks, or Git Hooks
- **THEN** the editor supports adding, editing, and removing entries using the corresponding profile schema
- **AND** validation identifies invalid rules, events, or duplicate hook IDs

### Requirement: Save or discard Marketplace edits

The editor SHALL keep catalog, profile, and agent file changes in a draft until save. It SHALL validate the draft and preserve files outside the edited set. It SHALL NOT apply a project or modify native plugin manifests.

#### Scenario: Save or discard

- **WHEN** the user saves a valid draft with F2 or the F10 save dialog
- **THEN** the editor persists the catalog and edited profile files and exits
- **WHEN** the user exits without saving
- **THEN** no draft changes or new files are written

#### Scenario: Invalid or conflicting draft

- **WHEN** a draft has invalid metadata, settings, rules, hooks, or paths, or an edited file changed externally
- **THEN** saving reports the affected file or field and preserves existing files

#### Scenario: Change an existing ID

- **WHEN** the user changes an existing Marketplace or profile ID
- **THEN** the editor warns that project references may need updating
- **AND** saving leaves those project files unchanged
- **AND** a profile ID change updates both the catalog declaration and `profile.yaml`
