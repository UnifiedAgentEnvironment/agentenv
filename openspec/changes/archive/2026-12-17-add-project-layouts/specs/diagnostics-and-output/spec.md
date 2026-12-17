## ADDED Requirements

### Requirement: Report specification move outcomes

The relocation interface SHALL report the move direction, both local checkouts, affected trees, managed link and exclusion changes, and any conflict or recovery action. It SHALL distinguish preview, cancellation, failure, and success.

#### Scenario: Move content into Code

- **WHEN** a user previews moving specifications from Config to Code
- **THEN** the preview calls out the files entering the code checkout before confirmation

#### Scenario: The Code index still records moved files

- **WHEN** a successful move to Config leaves verified code-side deletions unstaged
- **THEN** AgentEnv reports the affected paths and the pending index update

#### Scenario: A move needs recovery

- **WHEN** a failed move cannot be rolled back completely
- **THEN** AgentEnv identifies the preserved data, recovery record, and paths needing attention

## MODIFIED Requirements

### Requirement: Diagnose workspace drift

`doctor` SHALL validate the workspace under its selected project layout and report how to repair failing checks. It SHALL exit 0 when valid and 17 on drift. Manifest errors SHALL identify the specific field where available, including ambiguous skill names.

#### Scenario: Check an applied workspace

- **WHEN** doctor inspects a registered workspace
- **THEN** it checks the manifest digest, layout, specification location, target binding, code origin where required, enabled specification directories at their resolved root, configured project roots, managed links and generated files, and local Git exclusions
- **AND** it checks Marketplace and project-wide plugin state, resolved standalone skill identities, copied skill assets, generated instructions, and managed Claude settings

#### Scenario: A managed link is removed

- **WHEN** a managed specification link disappears from a checkout using the private specification layout
- **THEN** doctor reports the failed link check and exits 17

#### Scenario: A managed instruction copy is removed

- **WHEN** a configured project path's managed `AGENTS.md` copy disappears after apply
- **THEN** `doctor` reports the failed managed copy check and exits 17

#### Scenario: Check repository-owned specifications

- **WHEN** doctor inspects a single-repository workspace or a workspace with public specifications
- **THEN** it checks the enabled directories directly in the checkout and expects zero managed specification links

#### Scenario: Diagnose a workspace binding mismatch

- **WHEN** the manifest implies a different layout, specification location, or target from the registration
- **THEN** doctor reports the differing fields and exits 17
- **AND** it distinguishes a manual topology migration from a specification move or local registration reconciliation

### Requirement: Apply an existing workspace

`apply` SHALL use the registered checkout and private project configuration when a workspace is already bound. For an unbound project, apply SHALL resolve or select the checkout according to the layout as specified by [Workspace apply](../workspace-apply/spec.md). Apply SHALL reconcile managed instructions, standalone skills, layout-specific specification directories and links, local Git exclusions, Marketplace registrations, and project-wide plugins. It SHALL run diagnostics after applying changes and report remaining failures. `apply --dry-run` SHALL preview checkout changes without mutating the workspace. It SHALL preserve the existing ownership checks: modified managed files and unowned destinations SHALL not be overwritten automatically.

#### Scenario: An instruction copy is missing

- **WHEN** `doctor` reports a missing managed `AGENTS.md` copy
- **THEN** `apply` restores it in the registered checkout and subsequent `doctor` passes

#### Scenario: A managed file was edited in the checkout

- **WHEN** the current contents differ from AgentEnv's recorded copy
- **THEN** `apply` stops without replacing that file

#### Scenario: Review layout-dependent work

- **WHEN** apply runs with `--dry-run` against an existing checkout
- **THEN** the preview names the selected layout, effective specification location, and resolved specification root and lists applicable directory and link changes
