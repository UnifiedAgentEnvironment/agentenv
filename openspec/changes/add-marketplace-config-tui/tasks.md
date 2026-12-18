# Tasks

## 1. Framework and profile contract

- [x] 1.1 Align the Framework Marketplace and project contracts with profile-local `agents/<agent-id>/` files. Verify the documented directory trees, precedence, scope, and migration instructions.
- [x] 1.2 Extract path-based catalog and profile validation and add an editable representation for catalog metadata, profile YAML, and agent files. Verify IDs, duplicates, paths, native settings, hooks, rules, and round trips.
- [x] 1.3 Load agent-specific profile instructions and settings, detect legacy shared files with migration guidance, and preserve project agent files. Verify discovery and validation tests.

## 2. Runtime integration and examples

- [x] 2.1 Generate instructions per agent at each selected scope. Verify forced, root-selected, and path-selected profiles never leak instructions between agents.
- [x] 2.2 Merge root profile settings in documented order before project settings and command rules. Verify precedence, path-only warnings, ownership, and repeated apply.
- [x] 2.3 Migrate the dummy Marketplace's defaults and shared snippets into the appropriate profiles. Verify isolated apply and doctor with the migrated example.

## 3. Marketplace CLI and TUI

- [x] 3.1 Route `config --marketplace DIR` before project initialization and update help. Verify missing or invalid directories, conflicting arguments, and unchanged project mode.
- [x] 3.2 Build Marketplace Settings and Profiles tabs using project TUI navigation. Verify metadata editing, profile add, edit, remove, reorder, and relative paths.
- [x] 3.3 Add the expanded profile menu with Relative Path, Information, Agents, Command Rules, AI Hooks, and Git Hooks. Verify focus, navigation, and profile metadata editing.
- [x] 3.4 Reuse agent file previews and editors, rule controls, and hook forms. Verify native settings validation and edits for Codex and Claude Code.
- [x] 3.5 Implement safe multi-file save, conflict detection, F2 and F10 actions, and ID-change warnings. Verify invalid drafts and cancellation leave files intact.

## 4. Documentation and integration

- [x] 4.1 Document the command, two tabs, profile file layout, migration, scope, and YAML formatting behavior in the README and release notes. Check examples against CLI help.
- [x] 4.2 Verify the saved catalog and profiles work with discovery and project config remains independent. Run `cargo fmt --all -- --check`, `cargo clippy --all-targets --locked -- -D warnings`, and `cargo test --locked`.
