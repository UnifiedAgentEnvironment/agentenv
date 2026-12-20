# Project configuration TUI

**Contract version:** 2.0.0

## Purpose

`agentenv config [PROJECT_CONFIG_DIR] [--target DIR]` creates or edits the private project manifest in a full-screen terminal interface. With no path, it uses the current directory or the workspace selected from that directory. The interface has three top-level tabs: **Project Settings**, **Marketplaces**, and **Path Configuration**. Tab and Shift+Tab switch only these tabs. Enter opens or confirms the focused item; Esc backs out within a view. F10 opens the save/exit dialog from every tab.

## Requirements

### Requirement: Path settings and skill details

Path Configuration SHALL use a 40-character path navigation column and a details column using the remaining width. Enter or Right on a path SHALL expand its fields as a tree. Only one path SHALL be expanded at a time. Left or Esc from the expanded fields SHALL collapse the tree and return focus to the path list. The global scope SHALL show Command Rules immediately above Plugins. Child paths SHALL omit both fields.

Path Settings SHALL show the path relative to the target and display the absolute path of the selected directory as Resolved location below a blank line, wrapping long paths. The global scope SHALL resolve to the target root. The path browser SHALL display locations relative to the target root. Profiles and their details SHALL be separated by a blank row, with eight rows reserved for details. Enter or Right on a profile SHALL replace the profile list with hooks and command rules and show the selected hook's details below. Profile details SHALL show ID and name together and leave a blank row after the heading. Global and path skills SHALL share one table with a Scope column showing `[G]` or `[P]`. A blank row and 13 rows of skill details SHALL follow the table.

#### Scenario: Expand path settings

- **WHEN** a user opens a path from the Path Configuration list
- **THEN** the editor expands only that path and shows its relative and resolved paths in the details pane

### Requirement: Edit project settings

Project Settings SHALL expose Information (ID, Name, Version, Project Layout), Repository, Specification, Agents, and Environment variables in that order. A blank row SHALL precede Project Layout and Target Directory. Single Repository SHALL omit Repository and show the derived target in Information. Tab navigation SHALL use 40 characters and the form SHALL occupy the remaining width.

#### Scenario: Use the settings form

- **WHEN** the user opens a Project Settings section
- **THEN** the detail pane aligns settings and values, edits Information fields, toggles Boolean values with Space, and allows environment variables to be added, removed, and edited by key and value
- **AND** scalar Information and Repository fields enter edit mode in their existing rows and keep the cursor visible while editing
- **AND** directory browsers occupy the form column and return to it after selection or cancellation
- **AND** Environment variables appear in a Key and Value table with Add variable below it
- **AND** Specification leaves a blank row after Specification Location and displays Arc42, ADR, and Spec-Driven in a table with a Path column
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

#### Scenario: Configure a supported agent

- **WHEN** the user highlights Agents, the overview lists all supported agents in an Agent and Activated table
- **AND** Enter or Right on Agents immediately expands the navigation tree with the first agent selected
- **AND** Space on an agent toggles its activation in the manifest
- **AND** Enter on an agent focuses its Activate, Instructions, and Settings controls in a compact upper panel
- **AND** Activate shows the agent's current state and toggles with Space or Enter
- **AND** the navigation tree omits activation checkboxes
- **AND** Instructions and Settings appear on consecutive rows
- **AND** one blank row separates the controls from the file preview
- **AND** the lower panel previews the selected file, shows a vertical scrollbar with arrows, and scrolls with Shift+Up/Down without changing the menu selection
- **AND** Enter on a file opens the multiline editor and marks only the editor panel as focused
- **AND** Esc returns to the preview with the edited text held in memory

#### Scenario: Save or discard agent files

- **WHEN** the user edits agent instructions or settings
- **THEN** the editor targets `.agentenv/agents/<agent-id>/` with `AGENTS.md` and `config.toml` for Codex or `CLAUDE.md` and `settings.json` for Claude Code
- **AND** it validates edited settings in the native format before saving
- **AND** F2, Save & Exit, and Save & Apply persist changed files with the manifest, while Exit without Saving discards pending agent file changes

#### Scenario: Configure two repositories

- **WHEN** the user selects either split layout
- **THEN** Repository is the second section and its source and target controls are available before Specification

### Requirement: Manage Marketplaces

The Marketplaces tab SHALL show configured entries by marketplace name and source, without repeating the source type in the list. Users SHALL add entries with `a`, remove the selected entry with `x`, and edit it with Enter. Type SHALL be the first editable field, before Source, because the source editor depends on the type. For local entries, Source SHALL use the directory browser. Missing optional Ref or Sparse values SHALL display as unset and SHALL be omitted from YAML.

The detail area SHALL reserve 12 rows including padding for Marketplace properties and keep its profile and artefact panels visible, including when those panels have no content. Browse Profiles and Browse Artefacts SHALL align their counts using three and two spaces respectively. An unconfigured Marketplace SHALL show empty field values. Artefacts SHALL be informational and SHALL NOT be selectable as Marketplace settings. AgentEnv SHALL load local Marketplace metadata and previously cached remote metadata when the editor opens. Catalog status and errors SHALL be visible. The user SHALL be able to enable or disable AgentEnv profile metadata and native plugin registration for a Marketplace.

The Marketplace profile table SHALL show activation as `Req` or `Opt` and display tags. Profile and artefact panels SHALL show vertical scrollbars with arrows. During a manual refresh the editor SHALL show progress and display any failures before returning to the configuration. After a successful refresh the detail view SHALL show profiles and artefacts.

#### Scenario: Add a local Marketplace

- **WHEN** a user adds a Marketplace and selects `local` as its type
- **THEN** Source opens a directory browser, and the Marketplace catalog is refreshed after the source is saved

### Requirement: Refresh remote editor metadata on demand

The project editor SHALL read remote Marketplace and Git skill metadata from a machine-local cache. Starting the editor, opening a tab or selecting a skill for viewing SHALL NOT initiate a remote fetch. Confirming an edit to a Marketplace or skill SHALL load the missing metadata for the affected source and persist successful results in the local workspace cache. The footer SHALL show the most recent successful metadata update for the configured sources in UTC. F11 and Ctrl+R SHALL refresh the configured Marketplace and standalone Git skill sources for the current project draft. A refresh SHALL fetch each distinct source and ref once per run and persist successful remote metadata for reopening the editor.

#### Scenario: Open with an empty cache

- **WHEN** remote metadata has not been cached
- **THEN** the editor opens without waiting for Git and offers the refresh shortcuts
- **AND** matching descriptions from the applied workspace can still be displayed

#### Scenario: Change a Git skill ref

- **WHEN** a user confirms a new ref for a Git skill
- **THEN** the editor loads metadata for that ref if the required skill is missing from the workspace cache
- **AND** the updated metadata and timestamp remain available when the editor reopens

#### Scenario: Refresh with an unavailable remote

- **WHEN** fetching one source fails during a manual refresh
- **THEN** the editor retains the last successfully cached metadata for that source
- **AND** the refresh continues for the remaining sources and reports the failure

### Requirement: Configure project paths and scoped selections

The Path Configuration tab SHALL include a persistent `global` scope representing the repository root; it SHALL not be removable. Other paths SHALL be stored relative to the target checkout, browsed and created within that target, and SHALL NOT escape it. Users SHALL add and remove non-global paths with `a` and `x`.

The global scope SHALL be labeled `/ (global)`. Each scope SHALL expose its relative path, profiles, and skills. Only the global scope SHALL expose plugin activation. The detail pane SHALL display the relative path and the resolved target directory, wrapping long directory paths. Profiles SHALL be selectable from loaded Marketplace catalogs and may include per-hook activation. The profile table SHALL show Status, Marketplace, and Name, with profile metadata below. Disabling a profile in a scope SHALL also clear all hook selections for that profile and scope. A profile or skill selected globally SHALL be inherited and locked for child paths. Skills SHALL be shown in aligned Scope, Name, Type, and Source columns; inherited skills SHALL be read-only. Skills MAY be added, edited, and removed at a path. Empty optional values SHALL be omitted from YAML.

Global plugin selection SHALL list plugins from registered Marketplaces and show their name, description, version, and available owner and license in a nine-row details panel separated from the list by a blank row. Enter or Right on a plugin with hooks SHALL replace the plugin list with its read-only hooks and show the selected hook's details below. Profile details SHALL show ID, name, description, tags, and activation. Profile hook details SHALL show the profile, event or rule, hook or command, and status. Path skills SHALL allow selecting a Marketplace and one of its known skills, storing `type: marketplace`, the Marketplace ID as `source`, and the skill name as `name`. Apply SHALL copy resolved Marketplace skills to the registered target path using the same rules as other standalone skills.

The expanded path tree SHALL use short branches with a fixed left selection marker. Changing a parent selection SHALL reset its child selection to the first entry. Left and Right SHALL navigate between levels except while typing in an input field.

#### Scenario: Edit project command rules

- **WHEN** the user opens Command Rules in the global scope
- **THEN** the TUI lists the project's rules and shows the selected rule's command, decision, agents, and justification
- **AND** `a` creates a rule, Enter edits it, and `x` removes it
- **AND** the editor supports allow, ask, and deny, all configured agents or an explicit agent selection, and an optional justification
- **AND** saving validates the rule before changing the manifest, while Esc discards the draft
- **AND** rules declared by Marketplace profiles remain in the profile view

#### Scenario: Browse plugin hooks

- **WHEN** the user selects a global plugin
- **THEN** the plugin list and a nine-row details panel are shown with a blank row between them
- **AND** Enter or Right on a plugin with hooks replaces the list with read-only hooks and shows the selected hook's details below

#### Scenario: Browse a project path

- **WHEN** a user adds a path beneath the selected target
- **THEN** the browser permits navigation and directory creation only inside the target checkout

### Requirement: Save and apply configuration

Config SHALL load the existing manifest or use framework defaults. On save it SHALL validate and serialize the current public shape, prepare required directories owned by the config root, and synchronize profile and hook selections. Save & Apply SHALL attempt to refresh and verify availability of the configured Marketplace and standalone skill sources before saving the draft and SHALL use the same reconciliation as apply. A failed refresh SHALL warn and continue if the required source is available locally. A missing required source SHALL leave the draft open for editing. For Dual Repository with location Code, save-only SHALL leave target documentation preparation to explicit browser actions or apply.

#### Scenario: Save, apply, or leave the editor

- **WHEN** the user presses F2 or opens the F10 exit dialog
- **THEN** F2 saves directly and F10 offers Save & Exit, Save & Apply, Exit without Saving, and Continue Editing
- **AND** invalid configuration keeps the editor open with the validation error
- **AND** saved block sequences use two additional spaces of indentation and `artefacts` contains only discovered catalog kinds

#### Scenario: Save a portable public specification configuration

- **WHEN** Dual Repository with location Code has been selected, the repository source and documentation paths are valid, and no target is selected
- **THEN** Save & Exit records the layout and relative paths, and Save & Apply requests a valid target before reconciliation

### Requirement: Keep the TUI presentation consistent

Config SHALL use the shared Deep Petrol & Electric Lime theme from `src/ui/theme.rs`. The header and footer SHALL retain the branded background, logo, command badge, tab navigation, workspace/config location, keyboard help, and current-view status. Content layouts MAY use multiple panels or subdivided panes as appropriate; a fixed two-column layout SHALL NOT constrain every editor or browser. Within a screen, Tab and Shift+Tab SHALL be reserved for top-level tab navigation. Enter and Esc SHALL move between selection, detail, edit, and browser states; Space SHALL toggle Boolean and multi-select values where applicable.

The header SHALL show the application version in a muted color. The active tab and content area SHALL share a background, with the content background visible through padding and gutters. Inactive tabs SHALL use native Ratatui left, top, and right borders. Active panel edges SHALL be green. Scrollbars, including their arrows, SHALL use subtle neutral gray in every focus state. The left navigation column SHALL remain green while a menu or its expanded submenu has focus and return to the inactive accent when focus moves to the details or editor. Selected rows SHALL retain the panel background and use bold, light labels or a selection marker. Checkboxes SHALL retain their state colors. The footer SHALL show configuration modification state, white shortcut keys, muted explanations, and a cyan status. Dialogs SHALL have one row and column of inner padding. Terminal resize events SHALL trigger a redraw.

The footer SHALL show the Config ID, falling back to the configuration directory name when absent. New configurations SHALL set the ID automatically. The legend SHALL show Tab, Enter, F2, context-dependent F7 and F8, and F10 in that order. Ctrl+C SHALL open the exit dialog, and a completed save SHALL validate before returning to editing or exiting.

#### Scenario: Resize the terminal

- **WHEN** the terminal is resized while the configuration editor is open
- **THEN** the editor redraws the view with the shared header and footer

### Requirement: Share configuration controls

Equivalent Project and Marketplace controls SHALL follow the same conventions for selection, focus and keyboard input. Inline text editing SHALL support cursor movement, deletion and paste without replacing the surrounding form. Application-specific field validation, bounded directory roots and save behavior SHALL still apply.

#### Scenario: Edit with a shared control

- **WHEN** a user edits an inline text field, changes a Boolean or makes a selection
- **THEN** the control shows which item or value is active and only accepts actions available in that state
- **AND** read-only values and destructive operations retain their existing restrictions

#### Scenario: Return from the multiline editor

- **WHEN** a user presses Esc while editing an existing document
- **THEN** the editor returns to the preview or information view with the edited text held in memory
- **AND** adding files for a previously inactive Marketplace agent requires explicit acceptance

### Requirement: Use shared progress and workspace views

Interactive apply, doctor, workspace load, workspace cleanup, and workspace selection SHALL use the shared full-screen header/footer. Process views SHALL show phases on the left and expand the current phase to highlight its active substep. The right column SHALL contain the progress bar and activity log. A source fetch SHALL identify the Marketplace or skill before running Git. When the log overflows, it SHALL show a vertical scrollbar and support Shift+Up/Down. The log SHALL show the latest activity until the user scrolls upward. After completion, Up/Down SHALL let the user inspect each phase's substeps, and the view SHALL append a blank line and `Finished. Press Enter to close.` to the log and wait for Enter. Workspace selection SHALL list loadable workspaces on the left and details for the selected workspace on the right. Enter selects the workspace, while F10 or Esc exits without loading.

#### Scenario: An interactive process finishes

- **WHEN** apply, doctor, workspace load, or workspace cleanup finishes in the TUI
- **THEN** the step list, activity, and close prompt remain visible until the user presses Enter

#### Scenario: An interactive process encounters an error

- **WHEN** a process aborts after opening its progress view or reports failing diagnostics
- **THEN** the view SHALL distinguish warnings and errors, mark the failed step, and keep the error visible until Enter
- **AND** the error SHALL show the available file, configuration field, or source and any relevant corrective action

### Requirement: Select a project layout

Information SHALL show Project Layout after Version with one blank row between them. Before the first save, it SHALL preselect Dual Repository and allow a one-time choice of layout for an unbound project. An existing registration SHALL supply its effective layout when the field is unset. The draft choice SHALL update the Repository section, target, and specification browser root. A saved layout SHALL be read-only.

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

### Requirement: Present directory browser locations and actions

Directory browsers SHALL show `Current: <path>` followed by a blank row. `Use this directory` SHALL be followed by a blank row. `+ New Directory` SHALL appear after the directory list with a blank row before it.

Repository targets SHALL be displayed as absolute paths and the target browser SHALL start in the config directory's parent. Specification paths SHALL be relative to the effective specification root and remain inside it. Local Marketplace sources SHALL be displayed and saved relative to the config directory. Project paths SHALL be displayed and saved relative to the target root.

#### Scenario: Browse a local Marketplace beside the config directory

- **WHEN** a local Marketplace is selected from a sibling directory on the same volume
- **THEN** the browser displays and saves its path relative to the config directory

## Scenarios

### Create a project in an empty directory

- **WHEN** `agentenv config` starts in an empty directory
- **THEN** it presents the three tabs with default settings, allows a target checkout to be prepared, and saves a valid `.agentenv/project.yaml` plus the required private project structure

### Exit from the top-level view

- **WHEN** the user presses F10 from a tab's top-level view
- **THEN** the save/exit dialog offers the four save, discard, and continue choices
