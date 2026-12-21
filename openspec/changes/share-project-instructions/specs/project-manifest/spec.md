## ADDED Requirements

### Requirement: Configure Project documentation

The public specification list SHALL support a `project` entry with an
enablement value and a specification-root-relative `path`. When omitted,
including in existing manifests, Project SHALL be enabled at `docs/project`.
An explicit disabled value and a configured path SHALL survive a save and
reload. Validate the path with the same rules as Arc42 and ADR.

#### Scenario: Read an existing project

- **WHEN** a manifest has no Project entry
- **THEN** the effective Project setting is enabled at `docs/project`

#### Scenario: Disable or relocate Project

- **WHEN** a user disables Project or changes its path
- **THEN** saving and reloading preserves the explicit choice
- **AND** unsafe paths are rejected with a field-specific diagnostic
