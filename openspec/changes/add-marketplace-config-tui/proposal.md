# Proposal

## Why

Marketplace authors currently have to edit `.agentenv/marketplace.yaml` by hand. The project configuration TUI edits a different manifest and cannot manage a Marketplace catalog independently.

## What Changes

- Add `agentenv config --marketplace DIR` to create or edit the catalog at `DIR/.agentenv/marketplace.yaml` in the terminal.
- Provide a dedicated view for the Marketplace ID, optional name, and ordered profile declarations, including their relative paths.
- Validate the catalog before saving, preserve existing supported declarations, and offer save, discard, and continue actions.
- Keep project configuration and its existing `--target` and apply workflow separate from Marketplace editing.

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `configuration-tui`: Add a Marketplace catalog editing mode to the config command.

## Impact

The change affects CLI argument handling and help, the interactive configuration views, catalog validation and serialization, and documentation and tests. The Marketplace catalog format remains `uae@v2`. Profile files and native agent settings remain separate from this editor.
