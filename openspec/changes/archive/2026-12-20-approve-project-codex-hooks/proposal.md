# Approve project-enabled Codex hooks

## Why

AgentEnv generates `.codex/hooks.json` for selected Marketplace hooks. Codex also needs matching hook trust state. Project configuration already enables the hooks, so the managed environment should configure native trust without a second per-hook approval.

## What Changes

- Generate matching `hooks.state` entries with Codex-compatible `trusted_hash` values in `<targetdir>/.codex/config.toml` for every applicable enabled hook.
- Use the existing project selection as approval, consistently with Claude Code. Include hooks of forced profiles and respect agent filters and scope.
- Reconcile only AgentEnv-owned entries, preserve unrelated settings and remove stale entries.
- Account for Codex versions that ignore project-layer hook state by passing only verified approvals as session configuration when starting Codex through AgentEnv.

## Capabilities

- `configuration-tui` — show effective project hook selections.
- `marketplace-profiles` — resolve the enabled hooks for each agent.
- `workspace-apply` — generate, reconcile and diagnose project-local Codex hook state.
- `agent-start` — provide verified trust state to Codex versions that require a session-level entry.

## Impact

Existing selections remain valid. Applying an enabled hook also approves its current definition for Codex. Changes to a trusted Marketplace hook therefore become approved on the next apply; teams should review source updates through their normal repository process. No global Codex configuration is changed. The [Claude change](../2026-12-20-approve-project-claude-hooks/proposal.md) uses the same selection and scope contract with Claude's native format.

Codex currently reads hook state from user and session layers only. A project-local record alone does not grant trust to that version when Codex is launched directly. The design covers `agentenv start codex` and documents this limitation.
