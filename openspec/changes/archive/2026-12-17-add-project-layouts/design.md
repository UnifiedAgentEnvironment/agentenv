# Design

## Context

The V2 manifest currently requires `project.repository`. Loading config, creating directories, and browsing documentation assume the config root. Apply creates managed links into the target for private OpenSpec, Arc42, and ADR directories. Spec Kit startup also assumes the configuration directory is the specification owner.

## Goals / Non-Goals

Represent repository count separately from specification ownership and resolve both consistently across the editor and workspace lifecycle. Support a reviewed change of owner within an existing pair of repositories. Teams retain responsibility for repository merges, splits, history, hosting visibility, and publication.

## Decisions

### Separate topology from ownership in the V2 manifest

`projectLayout` is `single` or `dual`. Dual is precise because the model binds exactly one config checkout to one code checkout. In Dual Repository, `specificationLocation` selects `config` or `code`. It covers OpenSpec or Spec Kit and the configured Arc42 and ADR trees together.

| Project Layout | Specification Location | Code target | Specification root |
| --- | --- | --- | --- |
| `single` | Omitted | Config directory | Common root |
| `dual` | `config` | Separate code checkout | Config directory |
| `dual` | `code` | Separate code checkout | Code checkout |

For example, the layout-specific fields for a project with published specs are shown here.

```yaml
projectLayout: dual
specificationLocation: code
project:
  repository:
    type: github
    source: example-org/sample-project
```

With Single Repository the manifest omits both `specificationLocation` and `project.repository`. The two fields are independent of Git hosting visibility. `projectLayout` defaults to `dual`. In Dual Repository, `specificationLocation` defaults to `config`. Apply each default only when its field is omitted. Before the first save, the editor preselects these values for a new project and can record them as-is. The first successful save writes the effective layout and, for Dual Repository, the effective location. With an existing registration, the first save records the effective values for that registration.

### Resolve checkout first and then the specification root

Use one resolver for config, apply, preview, diagnostics, and agent start. Single Repository derives its target from the config directory and requires an existing Git worktree root at apply time. Dual Repository resolves a separate checkout from the local source, explicit target, registration, or interactive selection. Validate canonical roots, Git worktree identity, and the configured origin where applicable. Relative Marketplace and standalone skill sources continue to use the config root. Project paths continue to use the target root.

Resolve OpenSpec, Spec Kit, Arc42, and ADR paths from the specification root. The private projection keeps its managed links for OpenSpec, Arc42, and ADR. Code-owned specs and specs in Single Repository are ordinary checkout content at the root and shared by configured paths. Spec Kit continues to use `.specify/` and `specs/` in its owner root, and agent start receives that root through `SPECIFY_INIT_DIR`.

The registration records layout, specification location for Dual Repository, and target. A legacy registration implies `dual` and `config`. A manifest/registration mismatch stops ordinary apply, dry-run, and start before mutation. Doctor explains the mismatch. Normal apply remains a reconciliation within the current binding. It continues to own the usual generated instruction, skill, hook, and runtime artifacts.

### Make Specification Location editable through a dedicated move

Show Project Layout directly after Name. It stays read-only after its first successful save. Repository follows Information in Dual Repository and is omitted in Single Repository. In Dual Repository, put Specification Location under Specification, above the fields it controls. Directory pickers use the validated owner root and remember only relative paths. For Code with no valid target, the UI directs the user to Repository before opening a picker.

A new project chooses its initial location in the draft. An existing legacy manifest without a location first records its effective Config location. An established project without a local binding registers under its current location before moving. For an established Dual Repository workspace, selecting a different location starts a dedicated move preview using the saved configuration and currently registered roots. Complete other pending settings edits first. The ordinary save commands never treat the changed location as a draft property. Persist it when the confirmed move succeeds.

### Limit relocation to the configured specification trees

Preview the move in both directions. Inventory the enabled OpenSpec directory or Spec Kit's `.specify/` and companion `specs/`, plus enabled Arc42 and ADR directories. Collapse overlapping paths into a single move. Include ignored files inside those trees in the inventory so their contents cannot disappear silently. Keep the relative paths, the target binding, and the remaining project configuration unchanged.

Require both worktrees to be clean before the move, including staged, unstaged, and untracked changes. A clean status is only the first check. Detect committed destination conflicts, paths escaping either root, and links or special files inside source content that would make a faithful move ambiguous. Accept absent destinations, ordinary empty destination directories, and managed projection links that still match recorded ownership. Leave existing destination content intact and report conflicts. Where old visibility relied on Git exclusions, remove only entries proven to belong to the relevant AgentEnv projections. Preserve user-owned and shared entries and block the move when a surviving rule would hide the new destination.

The preview shows every source and destination, links and exclusions to retire or add, and the manifest and workspace state changes. A move to Code explicitly identifies the content that would enter the code checkout so the user can review it before confirming. A move to Config leaves any previously published Git history in the code repository.

On confirmation, lock the workspace, revalidate the preview against both worktrees and local records, stage and verify copies before retiring sources, and update the manifest location and registration only as part of the successful change. Record enough state to restore content, projection links, and exclusions if an operation fails. If restoration fails, keep the recovery record and any remaining copies, report the affected paths, and block ordinary apply and start until recovery. Reserve checks and metadata writes to the specification relocation so unrelated agent files and native settings are untouched. Leave the resulting Git changes for the team to review, commit, and publish.

### Keep repository topology migration manual

To switch between Single and Dual, start with clean Git worktrees and preserve the manifests, ignored project data, local exclusions, and workspace state needed for rollback. The team creates or combines the repositories, decides what to do with Git histories, moves the required content, and retires only old managed artifacts that match their records. The team updates the manifest and sets up a fresh workspace registration after reviewing the prepared roots. Use apply dry-run and doctor to check the resulting configuration.

When moving from Code to Config, the code index can still list tracked descendants of the relocated tree after the directory is vacated. Only the move may install a private projection at that vacated root while the index still lists those descendants, and only after verifying that all of them belong to the relocated inventory. A tracked file at the link path itself still blocks relocation. AgentEnv leaves the index intact and reports the code-side deletions to stage. The usual doctor and apply checks remain in force until the team records those deletions in the index.

## Risks / Trade-offs

- Git status cannot account for ignored content or local Git metadata. The move inventory and ownership checks explicitly cover these.
- A cross-checkout move has no single Git transaction. Staging, verification, rollback, and a durable recovery record keep partial failures from being treated as a successful move.
- A team may need coordinated commits across both repositories. Other existing checkouts may still have the old managed projection links. Document how to retire matching old links and refresh the local registration before taking the migrated paths.
- The two properties introduce dependency rules in the editor and parser. Their separate lifecycles keep location changes away from repository binding and Git history.
