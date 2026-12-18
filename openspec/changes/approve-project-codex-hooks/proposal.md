# Approve project-selected Codex hooks

## Why

AgentEnv generates `.codex/hooks.json` for selected Marketplace hooks. Codex also needs a matching trust record for each hook. Project leads already activate optional hooks through the private project configuration and should be able to carry that approval into generated project configuration.

## What Changes

- Record the definition approved when a project lead activates a Codex hook in the project configuration.
- Generate the matching `hooks.state` entries with Codex-compatible `trusted_hash` values in `<targetdir>/.codex/config.toml` when applying the project.
- Reconcile only AgentEnv-owned entries, preserve unrelated project settings, and remove approvals for deselected hooks.
- Require renewed approval when a selected hook definition changes. Existing ID-only selections remain usable and can be reviewed in the configuration UI to enable trust generation.
- Account for Codex versions that ignore project-layer hook state by passing only verified approvals as session configuration when starting Codex through AgentEnv.

## Capabilities

- `configuration-tui` — record and review the approved hook definition.
- `marketplace-profiles` — resolve selected hooks and detect changed definitions.
- `workspace-apply` — generate, reconcile and diagnose project-local Codex hook state.
- `agent-start` — provide verified trust state to Codex versions that require a session-level entry.

## Impact

The private selections file gains an optional approval snapshot. Existing selections still load. Apply changes the target's Codex configuration and local ownership state, and start may add narrowly scoped Codex configuration overrides. Claude Code and Git hooks retain their existing behavior. No global Codex configuration is changed.

Codex currently reads hook state from user and session layers only. A project-local record alone does not grant trust to that version when Codex is launched directly. The design covers `agentenv start codex` and documents this limitation.
