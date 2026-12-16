# Project configuration TUI

**Contract version:** 1.0.0

## Purpose

`agentenv config [PROJECT_CONFIG_DIR] [--target DIR]` creates or edits the private project manifest in a full-screen terminal interface. With no path, it uses the current directory or the workspace selected from that directory. The current interface has three top-level tabs: **Project Settings**, **Marketplaces**, and **Project Paths**. Tab and Shift+Tab switch only these tabs. Enter opens or confirms the focused item; Esc backs out within a view, and Esc at the top-level view opens the save/exit dialog. F10 opens that dialog from every tab.

## Requirements

### Requirement: Path settings and skill details

Path Configuration SHALL use a 50-character path navigation column and a details column using the remaining width. Enter or Right on a path SHALL expand its Path Settings inline. Only one path SHALL be expanded at a time. Left or Esc from Path Settings SHALL collapse it and return focus to the path list.

Path Settings SHALL show the relative path and display the resolved target directory below a blank line, wrapping long paths. Profile details and hooks SHALL be separated by a blank row. Skill details SHALL use a content-sized lower panel with aligned fields and an optional description below them. Three rows SHALL be reserved for the wrapped description even when it is absent.

### Requirement: Edit project settings

Project Settings SHALL expose Information (ID, name, version), Agents, Environment variables, Specification, and Repository. Information values SHALL be edited through the detail pane. Agents and Boolean settings SHALL toggle with Space. Environment variables SHALL be addable and removable; selecting an entry SHALL allow its key and value to be edited. Specification SHALL expose Arc42 and ADR enablement and paths, plus Spec-Driven enablement and framework. Path-valued settings SHALL use the directory browser, which SHALL allow directory creation. Repository type SHALL offer GitHub, remote Git, and local sources. Repository Source SHALL use text input for GitHub/remote and a directory browser for local; Target Directory SHALL use the directory browser and allow directory creation. Optional empty values such as `ref` SHALL be omitted from saved YAML, not emitted as null.

Project Settings SHALL use a 50-character section navigation column and a form column occupying the remaining width. The form SHALL align settings and values. Editors and directory browsers SHALL temporarily occupy the form column and return to it after selection or cancellation. Specification rows SHALL toggle enablement with Space and open the relevant path or framework editor with Enter.

The target directory SHALL be machine-local and SHALL NOT be serialized into `project.yaml`. For a local repository, the target SHALL immediately follow the selected Source directory, including when switching to the local type. The derived target SHALL be displayed read-only and no checkout SHALL be performed. For other repository types, changing repository or target settings SHALL offer to prepare the checkout. Project path selection SHALL be constrained to the target.

### Requirement: Manage Marketplaces

The Marketplaces tab SHALL show configured entries by marketplace name and source, without repeating the source type in the list. Users SHALL add entries with `a`, remove the selected entry with `x`, and edit it with Enter. Type SHALL be the first editable field, before Source, because the source editor depends on the type. For local entries, Source SHALL use the directory browser. Missing optional Ref or Sparse values SHALL display as unset and SHALL be omitted from YAML.

The detail area SHALL show the selected Marketplace properties in a content-sized upper panel and keep its profile and artefact panels visible, including when those panels have no content. Artefacts SHALL be informational and SHALL NOT be selectable as Marketplace settings. AgentEnv SHALL fetch and index the catalog on config entry and refetch after Marketplace settings change. Catalog status and errors SHALL be visible. The user SHALL be able to enable or disable AgentEnv profile metadata and native plugin registration for a Marketplace.

### Requirement: Configure project paths and scoped selections

The Project Paths tab SHALL include a persistent `global` scope representing the repository root; it SHALL not be removable. Other paths SHALL be stored relative to the target checkout, browsed and created within that target, and SHALL NOT escape it. Users SHALL add and remove non-global paths with `a` and `x`.

The global scope SHALL be labeled `/ (global)`. Each selected scope SHALL expose its relative path, profiles, and skills; the scope list SHALL not repeat the selected relative path in a second column. The detail pane SHALL align Relative path and Target directory as a two-column table. Profiles SHALL be selectable from loaded Marketplace catalogs and may include per-hook activation. The profile table SHALL show Status, Marketplace, Category, and Name in separate columns. A profile category SHALL come from its profile metadata. Disabling a profile in a scope SHALL also clear all hook selections for that profile and scope. A profile or skill selected globally SHALL be inherited and locked for child paths. Skills SHALL be shown in aligned Name, Type, and Source columns; inherited skills SHALL be marked `(global)` and SHALL NOT respond to Enter or otherwise be selectable for editing. Skills MAY be added, edited, and removed at a path. Empty optional values SHALL be omitted from YAML.

### Requirement: Save and apply configuration

Config SHALL load existing values into the editor; if `project.yaml` is absent, it SHALL start from framework defaults. On save it SHALL validate and serialize the current public manifest shape, create required private project directories, and synchronize profile/hook selections. The save dialog SHALL offer **Save and apply**, **Save only**, **Exit without saving**, and **Continue editing**. Save and apply SHALL run the same reconciliation as `agentenv apply`. Invalid configuration SHALL keep the editor open and show the validation error.

### Requirement: Keep the TUI presentation consistent

Config SHALL use the shared Deep Petrol & Electric Lime theme from `src/ui/theme.rs`. The header and footer SHALL retain the branded background, logo, command badge, tab navigation, workspace/config location, keyboard help, and current-view status. Content layouts MAY use multiple panels or subdivided panes as appropriate; a fixed two-column layout SHALL NOT constrain every editor or browser. Within a screen, Tab and Shift+Tab SHALL be reserved for top-level tab navigation. Enter and Esc SHALL move between selection, detail, edit, and browser states; Space SHALL toggle Boolean and multi-select values where applicable.

### Requirement: Use shared progress and workspace views

Interactive apply, doctor, workspace cleanup, and workspace selection SHALL use the shared full-screen header/footer. Process views SHALL show steps on the left and details for the active step on the right, and SHALL remain open after completion until F10 or Esc. Workspace selection SHALL list loadable workspaces on the left and details for the selected workspace on the right; Enter loads the workspace, while F10 or Esc exits without loading.

## Scenarios

### Create a project in an empty directory

- **WHEN** `agentenv config` starts in an empty directory
- **THEN** it presents the three tabs with default settings, allows a target checkout to be prepared, and saves a valid `project.yaml` plus the required private project structure

### Add a local Marketplace

- **WHEN** a user adds a Marketplace and selects `local` as its type
- **THEN** Source opens a directory browser, and the Marketplace catalog is refreshed after the source is saved

### Browse a project path

- **WHEN** a user adds a path beneath the selected target
- **THEN** the browser permits navigation and directory creation only inside the target checkout

### Exit from the top-level view

- **WHEN** the user presses Esc from a tab's top-level view
- **THEN** the save/exit dialog offers the four save, discard, and continue choices
