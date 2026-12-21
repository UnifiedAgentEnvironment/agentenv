## MODIFIED Requirements

### Requirement: Resolve command rules per agent

Apply SHALL combine project rules and explicitly selected profile rules for forced and optional profiles after checking their snapshots. Path-selected rules SHALL apply at project root. For each configured agent and normalized token prefix, it SHALL deduplicate rules and choose the most restrictive decision in the order `deny`, `ask`, `allow`. Source order SHALL not affect the result. Distinct prefixes SHALL remain distinct. An agent excluded by a rule or absent from the manifest SHALL receive no output for that rule.

#### Scenario: Conflicting decisions

- **WHEN** the project allows a prefix and a selected profile rule denies the same prefix for Codex
- **THEN** Codex receives the deny decision regardless of source order
- **AND** other agents receive their independently resolved decisions

#### Scenario: Skip an unselected rule

- **WHEN** a profile proposes a rule without a matching selection and the project independently declares the same prefix
- **THEN** AgentEnv reports the skipped profile rule and resolves the project rule normally

#### Scenario: Revoke a rule

- **WHEN** a previously selected profile rule is revoked
- **THEN** apply removes its owned native output unless another applicable rule requires it
- **AND** dry-run reports the planned removal without writing
