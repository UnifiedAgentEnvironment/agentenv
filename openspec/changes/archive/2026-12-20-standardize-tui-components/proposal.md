# Proposal

## Why

The project and Marketplace editors share the configuration shell and several widgets, but still implement navigation, directory browsing, field editing and detail panels in multiple places. Small changes to selection, scrolling or spacing can therefore affect one editor while leaving the other unchanged.

## What Changes

- Share tree, table, directory browser, field and selection components across Project and Marketplace configuration.
- Adopt shared rendering in workspace selection, catalog status, validation, configuration previews and progress panels.
- Apply consistent single-line editing and document preview behavior with the existing validation, persistence and path policies.

See the [design and adoption inventory](design.md).

## Capabilities

### New Capabilities

None.

### Modified Capabilities

- `configuration-tui`: Define consistency expectations for shared configuration widgets and interactions.

## Impact

The candidate areas are `src/console/tui.rs`, `config_screen.rs`, `marketplace_screen.rs`, `agent_settings.rs`, `command_rule_editor.rs` and `text_editor.rs`. The analysis also covers `table_layout.rs`, `console/browser.rs` and `cli/commands/workspace_selector.rs`. The change also introduces focused modules for field rendering, selection, text input, tables, trees and directory navigation.
