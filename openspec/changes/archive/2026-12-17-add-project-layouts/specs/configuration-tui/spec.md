## ADDED Requirements

### Requirement: Select a project layout

Information SHALL show Project Layout after Name. Before the first save, it SHALL preselect Dual Repository and allow a one-time choice of layout for an unbound project. An existing registration SHALL supply its effective layout when the field is unset. The draft choice SHALL update the Repository section, target, and specification browser root. A saved layout SHALL be read-only.

#### Scenario: Open a project without an explicit layout

- **WHEN** a user opens a new or unregistered project with no `projectLayout`
- **THEN** Information preselects Dual Repository and permits switching to Single Repository before the first save

#### Scenario: Open a registered legacy project

- **WHEN** a user opens a registered V2 project whose manifest omits `projectLayout`
- **THEN** Information shows the registered or inferred layout as the value to save
- **AND** saving records that layout explicitly

#### Scenario: Select Single Repository

- **WHEN** a user chooses Single Repository while creating a manifest
- **THEN** the TUI displays the config directory as the derived target, hides Repository, and uses that root for Project Paths and specification directory pickers

#### Scenario: Switch back before the first save

- **WHEN** a user switches from a split layout to Single Repository and back while creating a manifest
- **THEN** the editor restores the draft repository settings and resolves the effective target again

#### Scenario: First save fixes the layout

- **WHEN** F2, Save & Exit, or Save & Apply first saves an otherwise valid configuration
- **THEN** the editor writes the selected or preselected layout and, for Dual Repository, the selected or preselected location
- **AND** Project Layout is read-only in the resumed or reopened editor

#### Scenario: Open a saved project and try to change the layout

- **WHEN** the user selects Project Layout in a saved project
- **THEN** the editor displays the effective layout read-only and directs the user to the manual repository migration procedure

### Requirement: Edit specification location in Dual Repository

Specification SHALL offer Specification Location with choices Config and Code only for Dual Repository. A new project SHALL default to Config. An established workspace SHALL use a dedicated move preview and explicit confirmation to change location. Canceling SHALL leave the saved value unchanged. Ordinary saves SHALL preserve the established location.

#### Scenario: Configure Single Repository

- **WHEN** the layout is Single Repository
- **THEN** Specification Location is omitted and all specification paths use the common root

#### Scenario: Choose an initial location

- **WHEN** the user configures a new unsaved Dual Repository project
- **THEN** Specification Location defaults to Config, can be set to Code, and determines the specification browser root

#### Scenario: Save the specification location of a legacy project

- **WHEN** an existing legacy manifest without a location is saved as Dual Repository
- **THEN** the editor records its effective Config location and leaves any relocation to the move workflow

#### Scenario: Change the location of an established Dual Repository project

- **WHEN** the user chooses the other location in a registered workspace
- **THEN** the editor presents a read-only specification move plan and asks for explicit confirmation
- **AND** the file browsers continue to use the saved location until the move succeeds
- **AND** cancellation or failed validation leaves the current location and files intact

#### Scenario: Edit an established project without a local binding

- **WHEN** the user tries to change a saved location with no registered target
- **THEN** the editor directs the user to prepare and register the checkout with the current location before offering a move

### Requirement: Browse specification paths within the owner root

Directory pickers for Arc42, ADR, and configurable specification paths SHALL start within the effective specification root. They SHALL confine navigation and directory creation to that root and store relative paths. For Dual Repository with location Code, an unresolved or invalid target SHALL disable the picker and direct the user to Repository.

#### Scenario: Browse public specification directories

- **WHEN** the public specification layout has a valid target and the user edits an ADR, Arc42, or specification directory
- **THEN** the picker uses that checkout as its root and saves only the relative selection

#### Scenario: The public specification target is missing

- **WHEN** the user opens a specification picker before the target is valid
- **THEN** the editor directs the user to Repository and leaves the config folder untouched

#### Scenario: The public specification target changes

- **WHEN** the user subsequently selects a valid target or changes to a different valid target
- **THEN** the next picker opens inside the newly resolved checkout

#### Scenario: Browse the default private specification layout

- **WHEN** the user opens an existing private specification directory picker
- **THEN** it continues to use the config directory as its root

## MODIFIED Requirements

### Requirement: Edit project settings

Project Settings SHALL expose Information (ID, Name, Project Layout, Version), Repository, Agents, Environment variables, and Specification in that order. Single Repository SHALL omit Repository and show the derived target in Information. The section navigation SHALL use 50 characters and the form SHALL occupy the remaining width.

#### Scenario: Use the settings form

- **WHEN** the user opens a Project Settings section
- **THEN** the detail pane aligns settings and values, edits Information fields, toggles Boolean values with Space, and allows environment variables to be added, removed, and edited by key and value
- **AND** value editors and directory browsers temporarily occupy the form column and return to it after selection or cancellation
- **AND** Specification exposes Arc42 and ADR enablement and paths plus Spec-Driven enablement and framework, with Space toggling enablement and Enter opening the relevant path or framework editor

#### Scenario: Configure a split repository source or target

- **WHEN** the user edits Repository in a split layout
- **THEN** Repository Type offers GitHub, remote Git, and local sources, with text input for Git Source and a directory browser for local Source
- **AND** the Target Directory browser supports directory creation and checkout preparation for Git sources, with optional unset fields such as `ref` omitted from the saved YAML
- **AND** the local Source determines the read-only target immediately and requires no checkout preparation
- **AND** target paths remain machine-local and Project Paths selection is constrained to the target

#### Scenario: Configure a supported agent

- **WHEN** the user opens Agents
- **THEN** the overview lists active agents, and Enter opens a submenu for each supported agent with Activate, Instructions, and Settings in a compact upper panel
- **AND** toggling Activate adds or removes the manifest agent ID
- **AND** the lower panel previews the selected file and scrolls with Shift+Up/Down
- **AND** Enter on a file opens the multiline editor and Esc returns to the preview with the edited text held in memory

#### Scenario: Save or discard agent files

- **WHEN** the user edits agent instructions or settings
- **THEN** the editor targets `.agentenv/agents/<agent-id>/` with `AGENTS.md` and `config.toml` for Codex or `CLAUDE.md` and `settings.json` for Claude Code
- **AND** it validates edited settings in the native format before saving
- **AND** F2, Save & Exit, and Save & Apply persist changed files with the manifest, while Exit without Saving discards pending agent file changes

#### Scenario: Configure two repositories

- **WHEN** the user selects either split layout
- **THEN** Repository is the second section and its source and target controls are available before Specification

### Requirement: Save and apply configuration

Config SHALL load the existing manifest or use framework defaults. On save it SHALL validate and serialize the current public shape, prepare required directories owned by the config root, and synchronize profile and hook selections. Save & Apply SHALL use the same reconciliation as apply. For Dual Repository with location Code, save-only SHALL leave target documentation preparation to explicit browser actions or apply.

#### Scenario: Save, apply, or leave the editor

- **WHEN** the user presses F2 or opens the F10 exit dialog
- **THEN** F2 saves directly and F10 offers Save & Exit, Save & Apply, Exit without Saving, and Continue Editing
- **AND** invalid configuration keeps the editor open with the validation error
- **AND** saved block sequences use two additional spaces of indentation and `artefacts` contains only discovered catalog kinds

#### Scenario: Save a portable public specification configuration

- **WHEN** Dual Repository with location Code has been selected, the repository source and documentation paths are valid, and no target is selected
- **THEN** Save & Exit records the layout and relative paths, and Save & Apply requests a valid target before reconciliation
