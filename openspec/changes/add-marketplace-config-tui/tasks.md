# Tasks

## 1. Catalog model and validation

- [ ] 1.1 Extract path-based catalog validation from profile discovery while preserving existing loading behavior. Verify with catalog tests for valid declarations, duplicate IDs, missing profiles, mismatched IDs, and escaping paths.
- [ ] 1.2 Add an editable catalog representation that retains optional names, declaration order, and shorthand or explicit paths. Verify round trips and rejection of unsupported versions, malformed YAML, and unrecognized fields.
- [ ] 1.3 Add conflict-aware, safe catalog saving with validation before writes. Verify tests for new catalogs, external changes, symlink destinations, and failed validation leaving files intact.

## 2. CLI and terminal editor

- [ ] 2.1 Route `config --marketplace DIR` before project initialization and update CLI help. Verify argument tests for missing or invalid directories, conflicting arguments, and unchanged project mode.
- [ ] 2.2 Build the catalog view using shared terminal components, with editable ID and name and add, edit, remove, and reorder actions for profiles. Verify editor-state tests for both declaration forms and preserved ordering.
- [ ] 2.3 Add F2 and F10 save, discard, and continue flows with validation errors and an ID-change warning. Verify tests that invalid drafts stay open and cancellation writes nothing.

## 3. Documentation and integration

- [ ] 3.1 Document `agentenv config --marketplace DIR`, its catalog-only scope, profile prerequisites, and YAML formatting behavior in the README and release notes. Check examples against the CLI help.
- [ ] 3.2 Verify a saved catalog is accepted by existing profile discovery and a project config can still be edited independently. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --locked`.
