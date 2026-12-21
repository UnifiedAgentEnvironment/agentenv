## ADDED Requirements

### Requirement: Select profile hooks and command rules in Config

The profile view SHALL list individual hooks and command rules with their selected state and selection origin. Eligible items SHALL default to selected for trusted Marketplaces and unselected for untrusted Marketplaces. Selecting or deselecting an item SHALL record an explicit choice. Trusted forced profiles SHALL remain globally enabled, while untrusted forced profiles SHALL be explicitly selectable. Root selections inherited by paths SHALL remain locked in path views.

#### Scenario: Select a command rule

- **WHEN** the project lead selects a rule from an enabled profile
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

### Requirement: Configure Marketplace trust and opt-in

Config SHALL expose independent AgentEnv and trusted toggles for each project Marketplace. New entries SHALL default both toggles to false. Changing a source, ref, or sparse selection SHALL clear the old trust and source-bound selections. Existing explicit manifest values SHALL be preserved when editing unrelated fields.

#### Scenario: Enable AgentEnv

- **WHEN** the project lead enables AgentEnv for a new Marketplace
- **THEN** Config allows catalog discovery with trust still disabled
- **AND** forced profiles from that source require explicit selection

#### Scenario: Trust a Marketplace

- **WHEN** the project lead enables trust for an AgentEnv-enabled Marketplace
- **THEN** forced profiles become active at root and eligible items receive selected defaults in Config
- **AND** the project lead can deselect individual items before saving

#### Scenario: Remove trust

- **WHEN** the project lead disables trust for a previously trusted Marketplace
- **THEN** Config removes trust-generated selections and preserves explicit choices for the same source
- **AND** previously automatic forced profiles require explicit activation

#### Scenario: Change a trusted source

- **WHEN** the project lead changes the source, ref, or sparse selection of a trusted Marketplace
- **THEN** Config clears the old trust and source-bound selections
- **AND** the new source requires an explicit trust decision
