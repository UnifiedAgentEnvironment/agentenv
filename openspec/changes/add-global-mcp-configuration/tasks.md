# Tasks

## 1. Configuration

- [x] Add portable stdio and HTTP definitions and validation.
- [x] Support root project definitions and plugin server overrides.
- [x] Add profile definitions and trust-based selection snapshots.
- [x] Remove native settings from the Config editors and generate managed home defaults.

## 2. Runtime

- [x] Generate Claude project MCP configuration and Codex project TOML.
- [x] Discover installed plugin definitions and apply per-server selection.
- [x] Preserve existing Claude strict-mode and Codex opt-out state on migration.
- [x] Add fixed launch flags and reconcile owned entries.
- [x] Include MCP reconciliation in dry run, Doctor and Start.

## 3. Editors and contracts

- [x] Add the global MCP editor and plugin selection controls.
- [x] Add profile MCP editing in Marketplace Config.
- [x] Show profile hooks, rules and MCPs with Status, Type and Information.
- [x] Update Framework contracts and dummy repository documentation.
- [x] Remove obsolete native settings from the dummy project and Marketplace.

## 4. Verification

- [x] Compile the Rust targets and existing test sources.
- [x] Validate the OpenSpec change with strict validation.
- [x] Cover generated Claude JSON, Codex TOML, profile selection, disabled entries and placeholder conversion in integration tests.
- [ ] Verify native CLI behavior and interactive workflows in an isolated workspace.

## 5. MCP format and editor follow-up

- [x] Implement the proposed portable fields and native conversions in
  [MCP configuration format](mcp-format-design.md), including compatibility diagnostics.
- [x] Keep legacy agent-filtered entries from silently broadening their scope and report the migration.
- [x] Align the editor with Plugins, including focus, details, selection lists and draft handling.
- [x] Add key-value editing, argument parsing and F5/F6 ordering in both configuration screens.
- [x] Convert header and environment references, including bearer headers and unsupported templates.
- [x] Add the OAuth submenu with temporary client-secret support.
- [x] Test native conversions, editor draft handling, secret masking and narrow-panel rendering.
- [x] Add the Permissions submenu, Codex tool policy conversion and Claude project permission settings.
- [x] Test allow/deny conversion, default approval and preservation of unrelated Claude rules.
- [ ] Verify Claude credential provisioning and complete interactive workflows with the native CLIs.
