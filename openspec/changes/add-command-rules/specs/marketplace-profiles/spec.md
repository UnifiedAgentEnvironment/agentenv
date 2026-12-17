## ADDED Requirements

### Requirement: Load profile command rules

AgentEnv SHALL accept optional `commandRules` in Marketplace `profile.yaml` files using the same validation as project rules. It SHALL retain the rules and their source identity when resolving profiles. Forced profiles and optional profiles selected at root SHALL contribute rules globally. Rules from profiles selected only for a project path SHALL be skipped and reported.

#### Scenario: Resolve profile scopes

- **WHEN** a forced profile, a root-selected optional profile, and a path-only optional profile declare rules
- **THEN** the forced and root-selected profiles contribute rules
- **AND** AgentEnv reports the path-only rules as skipped

#### Scenario: Reject invalid profile rules

- **WHEN** a selected profile declares an invalid command rule or an unknown rule field
- **THEN** AgentEnv reports the Marketplace, profile, and rule before rendering

### Requirement: Record approval of optional profile allows

AgentEnv SHALL store explicit per-rule approvals for optional root-selected profiles in `.agentenv/selections.yaml` as `commandRules` snapshots alongside hook selections. A snapshot SHALL match the current Marketplace source, profile, root scope, normalized command tokens, `allow` decision, agent set, and justification. Missing or changed approvals SHALL not authorize an `allow` rule. Project and forced-profile allows SHALL not require approval. Optional-profile `ask` and `deny` rules SHALL apply without approval.

#### Scenario: Existing selections remain valid

- **WHEN** a selection file has hooks but no `commandRules` field
- **THEN** AgentEnv treats it as having no command-rule approvals and preserves its hooks

#### Scenario: Approve or revoke a rule

- **WHEN** the project lead explicitly approves or revokes an optional profile's root `allow` rule in config
- **THEN** AgentEnv persists or removes the matching snapshot without changing unrelated selections
- **AND** apply uses that recorded choice without prompting

#### Scenario: A rule changes after approval

- **WHEN** an approved rule's command, agents, or justification changes in the Marketplace while its decision remains `allow`
- **THEN** the old snapshot does not approve the new rule
- **AND** AgentEnv skips and reports an unapproved `allow` rule until it is approved again

#### Scenario: Change the decision

- **WHEN** a previously approved `allow` becomes `ask` or `deny`
- **THEN** AgentEnv applies the restriction without approval and the previous `allow` snapshot does not match the changed rule

#### Scenario: Restrict without approval

- **WHEN** a root-selected optional profile contains `allow`, `ask`, and `deny` rules without approvals
- **THEN** AgentEnv skips and reports the `allow` rule and applies the `ask` and `deny` rules
