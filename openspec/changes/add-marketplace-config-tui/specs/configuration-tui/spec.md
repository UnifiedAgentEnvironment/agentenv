# Spec Delta

## ADDED Requirements

### Requirement: Select Marketplace configuration mode

`agentenv config --marketplace DIR` SHALL open the interactive catalog editor for `DIR/.agentenv/marketplace.yaml`. `DIR` SHALL identify the Marketplace root. This mode SHALL be mutually exclusive with a project directory and `--target`.

#### Scenario: Open a Marketplace without a project

- **WHEN** a user runs `agentenv config --marketplace DIR`
- **THEN** the TUI opens the catalog for that directory without loading or creating `project.yaml`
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

### Requirement: Edit Marketplace catalog metadata

The Marketplace editor SHALL expose the catalog ID, optional name, and ordered profile declarations. It SHALL use `apiVersion: uae@v2` and support both profile IDs and explicit ID/path declarations.

#### Scenario: Create a catalog

- **WHEN** the selected Marketplace has no catalog
- **THEN** the editor opens a draft with an empty profile list and editable ID and name
- **AND** saving a valid draft creates `DIR/.agentenv/marketplace.yaml`

#### Scenario: Edit existing declarations

- **WHEN** the user opens a supported existing catalog
- **THEN** the editor displays its metadata and profile declarations in their saved order
- **AND** the user can add, edit, remove, and reorder declarations without changing profile files
- **AND** explicit paths are displayed relative to `.agentenv/` and remain explicit when saved

#### Scenario: Handle an unsupported catalog

- **WHEN** the existing catalog has an unsupported API version, invalid YAML, or fields the editor cannot preserve
- **THEN** the editor reports the problem and does not overwrite the file

#### Scenario: Change an existing Marketplace ID

- **WHEN** the user changes the ID of an existing catalog
- **THEN** the editor warns that projects using the old ID for skills may need updating
- **AND** saving leaves those project files unchanged

### Requirement: Validate Marketplace catalog drafts

The editor SHALL validate the catalog against the Marketplace contract before saving. Invalid drafts SHALL remain editable and SHALL NOT be written to disk.

#### Scenario: Invalid identifiers or duplicate profiles

- **WHEN** the draft contains an invalid Marketplace ID, an invalid profile ID, or duplicate profile IDs
- **THEN** saving is blocked and the relevant error is shown

#### Scenario: Invalid profile reference

- **WHEN** a declaration resolves outside the Marketplace, references a missing or invalid profile, or does not match the profile's ID
- **THEN** saving is blocked and the affected declaration is identified

#### Scenario: Empty catalog

- **WHEN** a valid Marketplace ID is entered and no profiles are declared
- **THEN** the catalog can be saved with an empty profile list

### Requirement: Save or discard Marketplace edits

The editor SHALL offer save, discard, and continue actions using the shared TUI conventions. Saving SHALL modify only the Marketplace catalog and SHALL NOT run project apply or alter referenced profiles or agent settings.

#### Scenario: Save or discard

- **WHEN** the user saves a valid draft with F2 or the F10 save dialog
- **THEN** the catalog is persisted and the editor exits
- **WHEN** the user exits without saving
- **THEN** no draft changes or new files are written

#### Scenario: Catalog changed externally

- **WHEN** the catalog changes on disk after the editor opens
- **THEN** saving reports the conflict and preserves the external changes
