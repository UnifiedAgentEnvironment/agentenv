## ADDED Requirements

### Requirement: Select profile hooks and command rules in Config

The profile view SHALL list individual hooks and command rules with their selected state. Selecting an item SHALL record approval and deselecting it SHALL revoke approval. Enabling a profile SHALL leave its items unselected unless saved selections already exist. Forced profiles SHALL remain globally enabled while their items are editable. Root selections inherited by paths SHALL remain locked in path views.

#### Scenario: Select a command rule

- **WHEN** the project lead selects a rule from a forced or optional profile at root or at a path
- **THEN** Config shows its command, decision, agents, and justification before saving the selection
- **AND** the selection records the matching rule snapshot and scope

#### Scenario: Select a hook

- **WHEN** the project lead toggles a hook in an enabled profile
- **THEN** Config saves or removes its ID for the profile and scope
- **AND** Git hooks are offered only at root

#### Scenario: Show the path notice

- **WHEN** the user opens `HOOKS / COMMAND RULES` for a non-global path
- **THEN** Config shows a red informational line directly below the heading explaining that hooks and rules are registered at project root, AI hooks run in the selected path, and command rules apply project-wide
- **AND** the line wraps when space is limited

#### Scenario: Show the global view

- **WHEN** the user opens the global `HOOKS / COMMAND RULES` view
- **THEN** Config omits the path notice
