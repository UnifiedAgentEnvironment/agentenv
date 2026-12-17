# Tasks

## 1. Manifest and framework contract

- [x] 1.1 Model independent `projectLayout: single|dual` and `specificationLocation: config|code` fields. Test defaults when either or both fields are omitted, explicit serialization, and rejection of a location on Single Repository.
- [x] 1.2 Update the framework contract and examples with the independent fields, valid configurations, owner-relative paths, and compatibility behavior. Verify that layout remains one-time, the location is mutable through relocation, and repository merges remain manual.

## 2. Target and specification resolution

- [x] 2.1 Derive targets by layout for the editor and CLI. Exercise single-repo Git roots with no origin, conflicting `--target`, separate local and remote repositories, path aliases, linked worktrees, identical origins, and existing workspace bindings.
- [x] 2.2 Resolve specification ownership after target resolution. Test Single, Dual with Config, and Dual with Code, including missing targets, escaping paths, disabled documentation, and unchanged local Marketplace and skill resolution.

## 3. Configuration TUI

- [x] 3.1 Add Project Layout after Name and make Repository the second section for Dual. Verify the Dual and Config preselection, the one-time choice before the first save, preservation of legacy registrations, the Single derived target, and read-only layout after saving.
- [x] 3.2 Add Specification Location for Dual and use it to root Arc42, ADR, and specification browsing. Verify initial selection, picker availability, root containment, and refusal to change an established location through ordinary save.
- [x] 3.3 Integrate the dedicated preview and confirmation for a registered Dual project. Verify that pending unrelated edits are resolved first, cancellation leaves the location intact, and new projects can save initial portable paths without a target. Document the controls and prerequisites.

## 4. Apply, doctor, and agent startup

- [x] 4.1 Prepare enabled documentation and specifications at the resolved root. Verify managed links for Dual with Config, direct directories for Single and Dual with Code, Spec Kit startup through the correct `SPECIFY_INIT_DIR`, and preservation of tracked target data.
- [x] 4.2 Record layout and location in workspace state and preserve the target binding. Test the legacy record fallback and clear mismatch diagnostics from dry-run, apply, doctor, and start. Verify dry-run performs zero writes. Document the manual topology migration checklist, including local exclusions and repository history.

## 5. Relocate specification trees in Dual Repository

- [x] 5.1 Build the read-only, scope-limited move plan. Test both directions, OpenSpec and Spec Kit, overlapping Arc42/ADR paths, ignored content, missing or dirty worktrees, conflicting pre-existing destinations, unsafe source entries, and user-owned or shared exclusions.
- [x] 5.2 Execute a confirmed plan under workspace locking. Stage and verify files, reconcile only specification links and exclusions, and write the location and state consistently. Test stale-preview refusal, moves in both directions, verified relocation of tracked source descendants with an untouched Git index, and unchanged repository bindings and unrelated settings.
- [x] 5.3 Record recovery information and restore the old state on failure. Inject failures during staging and finalization and verify either complete rollback or retained copies with an actionable recovery path. Document the move workflow, publication review, and reconciliation on teammates' existing checkouts.

## 6. End-to-end verification

- [x] 6.1 Exercise config, dry-run, apply, repeated apply, doctor, and startup for all three valid combinations, plus a confirmed specification move in both directions. Run `cargo test --locked`, `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `openspec validate add-project-layouts --strict`.

## Workflow follow-up

- Review the proposed fields and relocation scope before implementation.
- Archive the change once its implementation and verification tasks are complete.
