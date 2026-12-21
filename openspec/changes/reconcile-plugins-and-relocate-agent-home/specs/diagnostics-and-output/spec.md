## ADDED Requirements

### Requirement: Diagnose managed plugin and home drift

Doctor SHALL compare desired plugins, recorded ownership and native
installations in the managed home. It SHALL identify missing, obsolete,
incompatible or ambiguously owned installations and pending home migrations.
It SHALL report the affected agent and selector or path, with an actionable
remedy. Unrelated native plugins SHALL remain untouched.

#### Scenario: Detect plugin drift

- **WHEN** a managed plugin is removed from the manifest or native home
- **THEN** Doctor reports the pending removal or repair
- **AND** it does not install or uninstall plugins

#### Scenario: Native state cannot be inspected

- **WHEN** the native CLI is missing or returns invalid data for a required check
- **THEN** Doctor reports that the state could not be verified
- **AND** it does not treat the check as successful
