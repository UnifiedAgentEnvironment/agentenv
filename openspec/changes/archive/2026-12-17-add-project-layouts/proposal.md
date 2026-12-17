# Project layout and specification location

## Why

AgentEnv currently assumes separate config and code checkouts and stores specifications in the config checkout. Repository topology and specification ownership can evolve independently. Moving documentation between two existing repositories is a narrower operation than combining those repositories and deciding how to carry over their history.

## What Changes

- Add **Project Layout** under **Project Settings → Information** immediately after **Name**. Offer **Single Repository** and **Dual Repository**, with `projectLayout: dual` as the default. Persist the chosen or preselected value on the first save and show it read-only afterward.
- For Dual Repository, show **Repository** immediately after **Information** and offer **Specification Location** under **Specification**, persisted as `specificationLocation: config` or `specificationLocation: code`. Config is the default. For Single Repository, the config and target share one root and both the repository declaration and location selector are omitted.
- Resolve OpenSpec or Spec Kit, Arc42, and ADR paths consistently across the editor, checkout reconciliation, diagnostics, and agent startup. The existing V2 behavior without either field remains Dual Repository with specifications in Config.
- In an established Dual Repository project, change Specification Location through a dedicated, reviewed move with both worktrees clean. Scope the move to the enabled specification and documentation trees, their managed links and exclusions, and the corresponding manifest and workspace records.
- Keep a change between Single and Dual manual. AgentEnv checks the recorded layout before reconciliation. The project team handles repository consolidation, splitting, and Git history decisions.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `project-manifest` — independent layout and specification location fields, with conditional repository and location declarations.
- `configuration-tui` — immutable layout after initial save, location-aware directory browsing, and the confirmed specification move.
- `workspace-apply` — checkout resolution, specification ownership, and a dedicated relocation within Dual Repository.
- `diagnostics-and-output` — resolved specification root, relocation preview and conflicts, and stale workspace bindings.
- `agent-start` — Spec Kit initialization and refusal to start against an inconsistent layout or specification location.

## Impact

Update the UAE V2 framework contract and examples when implementing the change. AgentEnv changes span manifest handling, configuration UI, checkout and specification resolution, workspace state, spec-only reconciliation, and Spec Kit startup. Existing V2 projects keep their current behavior until the editor saves the explicit fields. Older readers may reject manifests with those fields.
