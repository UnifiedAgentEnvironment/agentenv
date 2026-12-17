# Project configuration TUI

**Contract version:** 1.0.0

## Purpose

`agentenv config [PROJECT_CONFIG_DIR] [--target DIR]` creates or edits the private project manifest in a full-screen terminal interface. With no path, it uses the current directory or the workspace selected from that directory. The interface has three top-level tabs: **Project Settings**, **Marketplaces**, and **Path Configuration**. Tab and Shift+Tab switch only these tabs. Enter opens or confirms the focused item; Esc backs out within a view. F10 opens the save/exit dialog from every tab.

## Requirements

### Requirement: Path settings and skill details

Path Configuration SHALL use a 50-character path navigation column and a details column using the remaining width. Enter or Right on a path SHALL expand its fields as a tree. Only one path SHALL be expanded at a time. Left or Esc from the expanded fields SHALL collapse the tree and return focus to the path list.

Path Settings SHALL show the relative path and display the resolved target directory below a blank line, wrapping long paths. Profile details and hooks SHALL be separated by a blank row. Skill details SHALL use a content-sized lower panel with aligned fields and an optional description below them. Three rows SHALL be reserved for the wrapped description even when it is absent.

### Requirement: Edit project settings

Project Settings SHALL expose Information (ID, name, version), Agents, Environment variables, Specification, and Repository. Information values SHALL be edited through the detail pane. Boolean settings SHALL toggle with Space. Environment variables SHALL be addable and removable; selecting an entry SHALL allow its key and value to be edited. Specification SHALL expose Arc42 and ADR enablement and paths, plus Spec-Driven enablement and framework. Path-valued settings SHALL use the directory browser, which SHALL allow directory creation. Repository type SHALL offer GitHub, remote Git, and local sources. Repository Source SHALL use text input for GitHub/remote and a directory browser for local; Target Directory SHALL use the directory browser and allow directory creation. Optional empty values such as `ref` SHALL be omitted from saved YAML, not emitted as null.

The Agents overview SHALL list active agents. Enter SHALL open a submenu for each supported agent. Selecting an agent SHALL show **Activate**, **Instructions**, and **Settings** in a compact upper panel. Activation SHALL add or remove that agent's ID in the manifest's `agents` sequence. A lower panel SHALL preview the selected file and scroll with Shift+Up/Down. Enter on a file SHALL open the multiline editor. Esc SHALL return to the preview with the edited text held in memory.

Agent file edits SHALL target the agent's root files under `.agentenv/agents/<agent-id>/`. Codex uses `AGENTS.md` and `config.toml`, and Claude Code uses `CLAUDE.md` and `settings.json`. Config SHALL validate edited settings in the agent's native format before saving. F2, Save & Exit, and Save & Apply SHALL persist the changed files with the manifest. Exit without Saving SHALL discard pending agent file changes.

Project Settings SHALL use a 50-character section navigation column and a form column occupying the remaining width. The form SHALL align settings and values. Editors and directory browsers SHALL temporarily occupy the form column and return to it after selection or cancellation. Specification rows SHALL toggle enablement with Space and open the relevant path or framework editor with Enter.

The target directory SHALL be machine-local and SHALL NOT be serialized into `.agentenv/project.yaml`. For a local repository, the target SHALL immediately follow the selected Source directory, including when switching to the local type. The derived target SHALL be displayed read-only and no checkout SHALL be performed. For other repository types, changing repository or target settings SHALL offer to prepare the checkout. Project path selection SHALL be constrained to the target.

### Requirement: Manage Marketplaces

The Marketplaces tab SHALL show configured entries by marketplace name and source, without repeating the source type in the list. Users SHALL add entries with `a`, remove the selected entry with `x`, and edit it with Enter. Type SHALL be the first editable field, before Source, because the source editor depends on the type. For local entries, Source SHALL use the directory browser. Missing optional Ref or Sparse values SHALL display as unset and SHALL be omitted from YAML.

The detail area SHALL reserve 14 rows including padding for Marketplace properties and keep its profile and artefact panels visible, including when those panels have no content. An unconfigured Marketplace SHALL show empty field values. Artefacts SHALL be informational and SHALL NOT be selectable as Marketplace settings. AgentEnv SHALL fetch and index the catalog on config entry and refetch after Marketplace settings change. Catalog status and errors SHALL be visible. The user SHALL be able to enable or disable AgentEnv profile metadata and native plugin registration for a Marketplace.

The Marketplace profile table SHALL show activation as `Req` or `Opt` and display tags. Fetch output SHALL appear in the right pane during loading. On failure it SHALL remain available for scrolling until Enter is pressed. After a successful fetch the detail view SHALL show profiles and artefacts.

### Requirement: Configure project paths and scoped selections

The Path Configuration tab SHALL include a persistent `global` scope representing the repository root; it SHALL not be removable. Other paths SHALL be stored relative to the target checkout, browsed and created within that target, and SHALL NOT escape it. Users SHALL add and remove non-global paths with `a` and `x`.

The global scope SHALL be labeled `/ (global)`. Each scope SHALL expose its relative path, profiles, and skills. Only the global scope SHALL expose plugin activation. The detail pane SHALL display the relative path and the resolved target directory, wrapping long directory paths. Profiles SHALL be selectable from loaded Marketplace catalogs and may include per-hook activation. The profile table SHALL show Status, Marketplace, and Name, with profile metadata and hooks below. Disabling a profile in a scope SHALL also clear all hook selections for that profile and scope. A profile or skill selected globally SHALL be inherited and locked for child paths. Skills SHALL be shown in aligned Name, Type, and Source columns; inherited skills SHALL be read-only. Skills MAY be added, edited, and removed at a path. Empty optional values SHALL be omitted from YAML.

Global plugin selection SHALL list plugins from registered Marketplaces and show their name, description, version, and available owner and license. Registered plugin hooks SHALL be displayed below the details as read-only information. Profile details SHALL show ID, name, description, tags, and activation, followed by Event and Hook columns. Path skills SHALL allow selecting a Marketplace and one of its known skills, storing `type: marketplace`, the Marketplace ID as `source`, and the skill name as `name`. Apply SHALL copy resolved Marketplace skills to the registered target path using the same rules as other standalone skills.

The expanded path tree SHALL use short branches with a fixed left selection marker. Changing a parent selection SHALL reset its child selection to the first entry. Left and Right SHALL navigate between levels except while typing in an input field.

### Requirement: Save and apply configuration

Config SHALL load existing values into the editor; if `.agentenv/project.yaml` is absent, it SHALL start from framework defaults. On save it SHALL validate and serialize the current public manifest shape, create required private project directories, and synchronize profile/hook selections. F2 SHALL save directly. The F10 exit dialog SHALL offer **Save & Exit**, **Save & Apply**, **Exit without Saving**, and **Continue Editing**. Save & Apply SHALL run the same reconciliation as `agentenv apply`. Invalid configuration SHALL keep the editor open and show the validation error. Saved sequences SHALL use two additional spaces of indentation, and `artefacts` SHALL contain only discovered catalog kinds.

### Requirement: Keep the TUI presentation consistent

Config SHALL use the shared Deep Petrol & Electric Lime theme from `src/ui/theme.rs`. The header and footer SHALL retain the branded background, logo, command badge, tab navigation, workspace/config location, keyboard help, and current-view status. Content layouts MAY use multiple panels or subdivided panes as appropriate; a fixed two-column layout SHALL NOT constrain every editor or browser. Within a screen, Tab and Shift+Tab SHALL be reserved for top-level tab navigation. Enter and Esc SHALL move between selection, detail, edit, and browser states; Space SHALL toggle Boolean and multi-select values where applicable.

The header SHALL show the application version in a muted color. The active tab and content area SHALL share a background, with the content background visible through padding and gutters. Inactive tabs SHALL use native Ratatui left, top, and right borders. Active panel edges SHALL be green and inactive edges cyan. Selected labels SHALL be bold and light; checkboxes SHALL retain their state colors. The footer SHALL show configuration modification state, white shortcut keys, muted explanations, and a cyan status. Dialogs SHALL have one row and column of inner padding. Terminal resize events SHALL trigger a redraw.

The footer SHALL show the Config ID, falling back to the configuration directory name when absent. New configurations SHALL set the ID automatically. The legend SHALL show Tab, Enter, F2, context-dependent F7 and F8, and F10 in that order. Ctrl+C SHALL open the exit dialog, and a completed save SHALL validate before returning to editing or exiting.

### Requirement: Use shared progress and workspace views

Interactive apply, doctor, workspace cleanup, and workspace selection SHALL use the shared full-screen header/footer. Process views SHALL show steps on the left and details for the active step on the right, and SHALL remain open after completion until F10 or Esc. Workspace selection SHALL list loadable workspaces on the left and details for the selected workspace on the right; Enter loads the workspace, while F10 or Esc exits without loading.

## Scenarios

### Create a project in an empty directory

- **WHEN** `agentenv config` starts in an empty directory
- **THEN** it presents the three tabs with default settings, allows a target checkout to be prepared, and saves a valid `.agentenv/project.yaml` plus the required private project structure

### Add a local Marketplace

- **WHEN** a user adds a Marketplace and selects `local` as its type
- **THEN** Source opens a directory browser, and the Marketplace catalog is refreshed after the source is saved

### Browse a project path

- **WHEN** a user adds a path beneath the selected target
- **THEN** the browser permits navigation and directory creation only inside the target checkout

### Exit from the top-level view

- **WHEN** the user presses F10 from a tab's top-level view
- **THEN** the save/exit dialog offers the four save, discard, and continue choices
