## MODIFIED Requirements

### Requirement: Resolve command rules per agent

Apply SHALL combine project rules and eligible saved profile rules after checking the Marketplace's AgentEnv and trust settings, profile activation, and matching rule snapshots. Trust-generated selections SHALL be eligible only while the source is trusted. Explicit selections SHALL remain eligible for an active profile from the same untrusted source. Path-selected rules SHALL apply at project root. For each configured agent and normalized token prefix, Apply SHALL deduplicate rules and choose the most restrictive decision in the order `deny`, `ask`, `allow`. Source order SHALL not affect the result. Distinct prefixes SHALL remain distinct. An agent excluded by a rule or absent from the manifest SHALL receive no output for that rule.

#### Scenario: Conflicting decisions

- **WHEN** the project allows a prefix and an eligible selected profile rule denies the same prefix for Codex
- **THEN** Codex receives the deny decision regardless of source order
- **AND** other agents receive their independently resolved decisions

#### Scenario: Skip an unselected rule

- **WHEN** a profile proposes a rule without a matching selection and the project independently declares the same prefix
- **THEN** AgentEnv reports the skipped profile rule and resolves the project rule normally

#### Scenario: Revoke a rule

- **WHEN** a previously selected profile rule is revoked
- **THEN** Apply removes its owned native output unless another applicable rule requires it
- **AND** dry-run reports the planned removal without writing

## ADDED Requirements

### Requirement: Enforce Marketplace trust during Apply

Apply SHALL use the manifest's current AgentEnv opt-in and trust settings and the saved profile and item selections. It SHALL NOT create selections or prompt for trust. Untrusted forced profiles SHALL require an explicit profile selection. Automatic item selections SHALL be ignored when trust is removed, and owned output no longer required SHALL be reconciled. Native plugin registration and native settings retain their existing behavior.

#### Scenario: Apply without saved choices

- **WHEN** an untrusted Marketplace declares a forced profile with hooks and rules
- **THEN** Apply does not activate the profile or its items
- **AND** Apply reports that Config can be used to select them

#### Scenario: Apply after trust is removed

- **WHEN** a previously trusted Marketplace is now untrusted
- **THEN** Apply excludes trust-generated hook and rule selections
- **AND** it preserves explicitly selected items only for explicitly active profiles
- **AND** it removes previously managed output that is no longer required

#### Scenario: Apply after a new profile item appears

- **WHEN** a trusted Marketplace adds a hook or rule after the last Config save
- **THEN** Apply does not implicitly select the new item
- **AND** Config can offer the trusted default on the next review
