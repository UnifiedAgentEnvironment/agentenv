# Proposal

## Why

Marketplace authors need to edit catalogs and profile files together. The existing project editor provides a familiar navigation and file-editing pattern. Marketplace-wide agent defaults also couple unrelated profiles, while a shared profile `AGENTS.md` cannot express agent-specific guidance.

## What Changes

- Add `agentenv config --marketplace DIR` with **Marketplace Settings** and **Profiles** tabs modeled on the project configuration TUI.
- Edit catalog metadata and profile references, then edit each profile's metadata, agent files, command rules, AI hooks, and Git hooks through a nested profile menu.
- Move native instructions and settings to `agents/<agent-id>/` beside each `profile.yaml`. Replace shared profile `AGENTS.md` and Marketplace-wide `.agentenv/agents/` defaults with these files.
- Update profile discovery, instruction generation, and settings reconciliation to respect profile activation, agent identity, and scope. Migrate the dummy Marketplace and document the new layout.
- Keep project configuration and its existing apply workflow separate from Marketplace editing.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `configuration-tui`: Add a two-tab Marketplace editor with nested profile sections and agent file editing.
- `marketplace-profiles`: Resolve instructions and native settings from profile-local agent directories.

## Impact

The change affects CLI routing, TUI navigation and editors, catalog and profile validation, runtime settings and guidance, the Framework contract, and the dummy Marketplace. Existing Marketplace authors must move legacy defaults and shared snippets to the appropriate profiles. Project agent files remain in `.agentenv/agents/<agent-id>/`.
