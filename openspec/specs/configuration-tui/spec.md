# Project and Marketplace configuration TUI

**Contract version:** 2.0.0

## Purpose

`agentenv config [PROJECT_CONFIG_DIR] [--target DIR]` creates or edits the private project manifest in a full-screen terminal interface. With no path, it uses the current directory or the workspace selected from that directory. The project editor has three top-level tabs: **Project Settings**, **Marketplaces**, and **Path Configuration**. `agentenv config --marketplace DIR` opens the separate Marketplace editor. Tab and Shift+Tab switch top-level tabs. Enter opens or confirms the focused item. Esc backs out within a view. F10 opens the save/exit dialog from every tab.

## Requirements

### Requirement: Path settings and skill details

Path Configuration SHALL use a 40-character navigation column beside a details column. Enter or Right SHALL expand only the focused path. Left or Esc SHALL collapse the tree. Each scope SHALL show Relative Path, Instructions, and Command Rules in that order. The global scope SHALL additionally show Plugins before Profiles and Skills. Other scopes SHALL omit Plugins and show project-wide command rules read-only.

#### Scenario: Edit instructions for a scope

- **WHEN** a user opens Instructions under Global or a project path
- **THEN** the details column shows a multiline preview and opens a large editor directly
- **AND** Global edits `.agentenv/agents/AGENTS.md` and a project path edits `.agentenv/agents/paths/<project-path>/AGENTS.md`
- **AND** Esc returns to the preview, Shift+Up/Down scrolls it, and save or discard follows the project configuration workflow
- **AND** changing a path keeps its draft at the new location without overwriting existing instructions
- **AND** renaming or removing a path preserves its existing private template for review

#### Scenario: Inspect configured profiles and skills

- **WHEN** a user opens a path's Profiles or Skills
- **THEN** Profiles reserves eight detail rows separated from the list by a blank row, shows ID and name together and leaves a blank row after the heading
- **AND** Enter or Right on a profile replaces the list with hooks and command rules and shows the selected hook below
- **AND** Skills combines global and scoped skills in one table with `[G]` or `[P]` in the Scope column and reserves 15 detail rows after a blank row
- **AND** Skill Details always shows Type, Source, Ref, Sparse, and Name, displaying `-` for unset values
- **AND** Sparse is editable for GitHub and remote skills and the details pane leaves room for the description

#### Scenario: Expand path settings

- **WHEN** a user opens a path from the Path Configuration list
- **THEN** the editor expands only that path and shows its relative path and, after a blank row, its absolute Resolved location, wrapping long paths
- **AND** the global scope resolves to the target root and the path browser displays locations relative to that root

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

#### Scenario: Configure agents

- **WHEN** the user highlights Agents
- **THEN** the tree lists supported agents and their activation state
- **AND** individual agents retain Activate and Settings controls
- **AND** shared instructions are available under Path Configuration

#### Scenario: Save or discard agent files

- **WHEN** the user edits native agent settings or scoped instructions
- **THEN** the editor targets the corresponding native settings file or scope template
- **AND** it validates edited settings in the native format before saving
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

#### Scenario: Create a project in an empty directory

- **WHEN** `agentenv config` starts in an empty directory
- **THEN** it presents the three tabs with default settings, allows a target checkout to be prepared, and saves a valid `.agentenv/project.yaml` plus the required private project structure

### Requirement: Manage Marketplaces

The Marketplaces tab SHALL list entries by name and source. Users SHALL add with `a`, remove with `x`, and edit with Enter. Type SHALL precede Source. Missing Ref or Sparse values SHALL display as unset and be omitted from YAML. The editor SHALL allow profile integration and native plugin integration to be toggled independently.

#### Scenario: Inspect Marketplace metadata

- **WHEN** the user highlights a Marketplace entry
- **THEN** the detail area reserves 12 rows for properties and padding, displays empty values for an unconfigured entry, and keeps both profile and informational artefact panels visible
- **AND** Browse Profiles and Browse Artefacts precede their counts with three and two spaces respectively
- **AND** catalog status and errors are visible, activation appears as `Req` or `Opt` beside profile tags, and overflowing panels have scrollbars with arrows

#### Scenario: Add a local Marketplace

- **WHEN** a user adds a Marketplace and selects `local` as its type
- **THEN** Source opens a directory browser, and the Marketplace catalog is refreshed after the source is saved

### Requirement: Refresh remote editor metadata on demand

The project editor SHALL read Marketplace and Git skill metadata from the local workspace cache. Opening the editor, browsing tabs, and viewing skills SHALL NOT fetch remotes. F11 and Ctrl+R SHALL refresh configured Marketplace and standalone Git skill sources for the current draft. The footer SHALL show the last successful refresh time in UTC.

#### Scenario: Refresh configured sources

- **WHEN** the user refreshes metadata from the project editor
- **THEN** each distinct source and ref is fetched once, progress is displayed, and successful results are cached for future sessions
- **AND** the editor shows any failures before returning to configuration and displays available profiles and artefacts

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

Path Configuration SHALL retain the nonremovable `/ (global)` scope. Other paths SHALL be added with `a`, removed with `x`, and stored relative to the target. Each scope SHALL offer profiles and skills. Root selections SHALL be inherited and locked for child paths. Disabling a profile SHALL clear its hook selections in that scope.

#### Scenario: Browse and change a scoped selection

- **WHEN** the user browses an expanded project path
- **THEN** the tree uses short branches and a fixed left marker, Left and Right navigate except during input, and changing a parent selects its first child
- **AND** the profile table shows Status, Marketplace, and Name above the profile metadata and available approval controls
- **AND** skills show Scope, Name, Type, and Source, and local entries can be added, edited, and removed
- **AND** a Marketplace skill is stored with `type: marketplace`, the Marketplace ID as `source`, and its `name`
- **AND** saved YAML omits unset optional values

#### Scenario: Inspect global plugins

- **WHEN** the user opens Plugins under `/ (global)`
- **THEN** the list uses registered Marketplaces and shows the selected plugin’s name, description, version, and available owner and license in a nine-row panel below a blank row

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

Config SHALL load an existing manifest or use framework defaults. On save it SHALL validate and serialize the public shape, prepare config-owned directories, and synchronize profile and hook selections. Save & Apply SHALL verify available sources before saving and use the same reconciliation as apply.

#### Scenario: Edit a Git skill directory

- **WHEN** a user edits a GitHub or remote standalone skill
- **THEN** Config offers an optional repository-relative `sparse` directory and validates its path
- **AND** saving preserves the directory and other skill fields
- **AND** changing the source type to local or Marketplace removes `sparse`

#### Scenario: Save and apply when a remote fetch fails

- **WHEN** Save & Apply cannot refresh a Marketplace or standalone skill source
- **THEN** a verified local copy allows the operation to continue with a warning
- **AND** a missing required source leaves the draft open for editing

#### Scenario: Save, apply, or leave the editor

- **WHEN** the user presses F2 or opens the F10 exit dialog
- **THEN** F2 saves directly and F10 offers Save & Exit, Save & Apply, Exit without Saving, and Continue Editing
- **AND** invalid configuration keeps the editor open with the validation error
- **AND** saved block sequences use two additional spaces of indentation and `artefacts` contains only discovered catalog kinds

#### Scenario: Save a portable public specification configuration

- **WHEN** Dual Repository with location Code has been selected, the repository source and documentation paths are valid, and no target is selected
- **THEN** Save & Exit records the layout and relative paths, and Save & Apply requests a valid target before reconciliation

#### Scenario: Exit from the top-level view

- **WHEN** the user presses F10 from a tab's top-level view
- **THEN** the save/exit dialog offers the four save, discard, and continue choices

### Requirement: Keep the TUI presentation consistent

Config SHALL use the shared Deep Petrol & Electric Lime theme. The header and footer SHALL retain the logo, command badge, tabs, Config ID, keyboard help, and status. Tab and Shift+Tab SHALL switch top-level tabs. Enter and Esc SHALL navigate selection, detail, and edit states. Space SHALL toggle Boolean and multiselect values where applicable.

#### Scenario: Inspect focus, layout, and shortcut labels

- **WHEN** a user browses a project or Marketplace editor
- **THEN** layouts size their panes for the current view, dialogs have one row and column of inner padding, and the header shows the version in muted color
- **AND** the active tab and content share a background, inactive tabs use left, top, and right borders, and focused panels use green edges
- **AND** the left edge stays green while its tree has focus and selected rows retain the panel background with bold labels or a selection marker
- **AND** checkboxes retain state colors and scrollbars stay neutral gray
- **AND** the footer shows modification state, white shortcut keys, muted explanations, and a cyan status, using the config directory name if the ID is unavailable
- **AND** new configurations set their ID automatically, context-specific shortcuts appear when available, Ctrl+C opens the exit dialog, and saving validates the draft
- **AND** when a focused control supports toggling, the shortcut legend shows `Space Toggle` after the Enter action when present and before function-key actions
- **AND** Enter is labeled `Select` consistently in shortcut legends
- **AND** when Escape appears in a shortcut legend, it appears first
- **AND** editable profile, hook, and plugin selections show the same shortcut
- **AND** on narrow terminals the toggle hint remains visible, using another footer row when needed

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

### Requirement: Edit a Marketplace and its profiles

`agentenv config --marketplace DIR` SHALL open the interactive editor for `DIR/.agentenv/marketplace.yaml`. The catalog MUST exist. A project directory, `--target`, and `--json` SHALL be rejected in this mode. The **Marketplace Settings** tab SHALL offer inline catalog ID and name editing. The **Profiles** tab SHALL show a profile summary and offer **+ Add Profile** after the list.

#### Scenario: Open a profile

- **WHEN** a user opens a profile
- **THEN** the tree shows Information, Relative Path, Agents, Command Rules, and Hooks in that order and remains visible during editing
- **AND** Information edits ID, Name, and Tags inline, Description in a separate multiline editor below the information, and Activation in a full-panel selection
- **AND** the directory browser is bounded to the catalog directory and shows paths relative to it

#### Scenario: Edit profile settings and hooks

- **WHEN** the user opens a profile's Agents, Command Rules, or Hooks section
- **THEN** Agents expands into the individual agent settings and previews the selected profile's files, using the same editing controls as Project Settings
- **AND** Command Rules lists Agents, Command, Decision, and Justification and allows editing in the detail panel
- **AND** Hooks shows AI above Git with a blank row between the groups when both are present, lists Type, Event, ID, and Matcher, and shows Command and Windows Command in the details
- **AND** F5/F6 reorders entries when possible, with hooks staying in their group
- **AND** a new hook's type is selected first and stays fixed, and Git hooks have no matcher
- **AND** inline command editing wraps a single logical line for Command and Windows Command where present

#### Scenario: Save or discard Marketplace edits

- **WHEN** the user saves, discards, or continues editing from the Marketplace editor
- **THEN** F2 at the top level and Save & Exit write a valid draft, while Exit without Saving discards it
- **AND** conflicting external changes or invalid fields prevent saving and show the affected file or field
- **AND** removing a profile declaration preserves its files, and changing a Marketplace or profile ID warns about existing project references
- **AND** the editor leaves project files and native plugin manifests untouched

### Requirement: Use shared progress and workspace views

Apply, Doctor, Workspace Load, Workspace Cleanup, and workspace selection SHALL share a header and footer. Progress views SHALL expand the active phase on the left. The right pane SHALL show a progress bar and a log with status and message columns. A phase or task SHALL start as `WORK` and update in place to `DONE`, `WARN`, or `ERROR`.

#### Scenario: Read the activity log while work is in progress

- **WHEN** a process reports a task, a source fetch, or an informational message
- **THEN** the task or fetch gets a status row, with the Marketplace or skill identified before Git runs, and standalone information is labeled `INFO`
- **AND** wrapped text aligns with the message column, and overflowing activity shows a scrollbar and scrolls with Shift+Up/Down
- **AND** the log follows new output until the user scrolls upward

#### Scenario: Choose a workspace

- **WHEN** the workspace selector opens
- **THEN** it lists loadable workspaces on the left and selected workspace details on the right, with Enter to select and F10 or Esc to exit

#### Scenario: Continue after a failed source refresh

- **WHEN** Apply falls back to a verified local source after a remote fetch failure
- **THEN** the fetch row changes from `WORK` to `WARN` and the log reports the fallback and corrective guidance

#### Scenario: An interactive process finishes

- **WHEN** apply, doctor, workspace load, or workspace cleanup finishes in the TUI
- **THEN** the view appends a blank line and `Finished. Press Enter to close.` and waits for Enter
- **AND** Up/Down lets the user inspect each phase and its substeps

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

#### Scenario: Resolve browser paths against the current context

- **WHEN** a user browses a repository target, specification, or project path
- **THEN** the repository target browser starts in the config directory’s parent and displays absolute paths
- **AND** specification paths remain relative to and inside their effective specification root, while project paths remain relative to and inside the target

#### Scenario: Browse a local Marketplace beside the config directory

- **WHEN** a local Marketplace is selected from a sibling directory on the same volume
- **THEN** the browser displays and saves its path relative to the config directory

### Requirement: Select profile hooks and command rules in Config

The profile view SHALL list individual hooks and command rules with their selected state and selection origin. Eligible items SHALL default to selected for trusted Marketplaces and unselected for untrusted Marketplaces. Selecting or deselecting an item SHALL record an explicit choice. Trusted forced profiles SHALL remain globally enabled, while untrusted forced profiles SHALL be explicitly selectable. Root selections inherited by paths SHALL remain locked in path views.

#### Scenario: Select a command rule

- **WHEN** the project lead selects a rule from an enabled profile
- **THEN** Config shows its command, decision, agents, and justification before saving the selection
- **AND** the selection records the matching rule snapshot and scope

#### Scenario: Select a hook

- **WHEN** the project lead toggles a hook in an enabled profile
- **THEN** Config saves or removes its ID for the profile and scope
- **AND** Git hooks are offered only at root

#### Scenario: Show the path notice

- **WHEN** the user opens `HOOKS / COMMAND RULES` for a non-global path
- **THEN** Config shows a red informational line directly below the heading explaining that hooks and rules are registered at project root, AI hooks run in the selected path, and command rules apply project-wide
- **AND** the line wraps when space is limited

#### Scenario: Show the global view

- **WHEN** the user opens the global `HOOKS / COMMAND RULES` view
- **THEN** Config omits the path notice

### Requirement: Configure Marketplace trust and opt-in

Config SHALL expose independent AgentEnv and trusted toggles for each project Marketplace. New entries SHALL default both toggles to false. Changing a source, ref, or sparse selection SHALL clear the old trust and source-bound selections. Existing explicit manifest values SHALL be preserved when editing unrelated fields.

#### Scenario: Enable AgentEnv

- **WHEN** the project lead enables AgentEnv for a new Marketplace
- **THEN** Config allows catalog discovery with trust still disabled
- **AND** forced profiles from that source require explicit selection

#### Scenario: Trust a Marketplace

- **WHEN** the project lead enables trust for an AgentEnv-enabled Marketplace
- **THEN** forced profiles become active at root and eligible items receive selected defaults in Config
- **AND** the project lead can deselect individual items before saving

#### Scenario: Remove trust

- **WHEN** the project lead disables trust for a previously trusted Marketplace
- **THEN** Config removes trust-generated selections and preserves explicit choices for the same source
- **AND** previously automatic forced profiles require explicit activation

#### Scenario: Change a trusted source

- **WHEN** the project lead changes the source, ref, or sparse selection of a trusted Marketplace
- **THEN** Config clears the old trust and source-bound selections
- **AND** the new source requires an explicit trust decision
